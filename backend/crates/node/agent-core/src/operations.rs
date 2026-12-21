//! Operation ids, deadlines, and the durable deduplication ledger.
//!
//! Every mutating node request carries an [`OperationContext`]: a panel-minted
//! id plus a deadline. [`OperationLedger`] records the terminal outcome of
//! each id so a retry with the same payload replays the recorded outcome
//! instead of repeating the work, a retry with a changed payload is refused as
//! a conflict, and an operation that arrives after its deadline is refused
//! before it starts. Records older than the retention window are pruned so the
//! backing store stays bounded.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The longest operation id the ledger accepts.
pub const MAX_OPERATION_ID_LEN: usize = 64;

/// How long a completed operation stays deduplicated by default.
pub const DEFAULT_RETENTION_SECONDS: i64 = 24 * 60 * 60;

/// A panel-minted operation identifier.
///
/// The id is non-blank and at most [`MAX_OPERATION_ID_LEN`] characters long.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperationId(String);

impl OperationId {
    /// Validate and wrap an operation id.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Invalid`] when the id is blank or longer than
    /// [`MAX_OPERATION_ID_LEN`] characters.
    pub fn parse(value: impl Into<String>) -> Result<Self, OperationError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(OperationError::Invalid(
                "an operation id must not be blank".to_owned(),
            ));
        }
        if value.chars().count() > MAX_OPERATION_ID_LEN {
            return Err(OperationError::Invalid(format!(
                "an operation id must be at most {MAX_OPERATION_ID_LEN} characters"
            )));
        }
        Ok(Self(value))
    }

    /// The id as the panel wrote it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OperationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The instant after which a mutation must no longer start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct OperationDeadline(Timestamp);

impl OperationDeadline {
    /// Wrap an instant as a deadline.
    #[must_use]
    pub fn from_timestamp(at: Timestamp) -> Self {
        Self(at)
    }

    /// Parse a deadline from milliseconds since the Unix epoch.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Invalid`] when `unix_ms` is outside the range
    /// a [`Timestamp`] can represent.
    pub fn from_unix_ms(unix_ms: i64) -> Result<Self, OperationError> {
        Timestamp::from_millisecond(unix_ms)
            .map(Self)
            .map_err(|error| {
                OperationError::Invalid(format!("invalid operation deadline: {error}"))
            })
    }

    /// The deadline in milliseconds since the Unix epoch.
    #[must_use]
    pub fn as_unix_ms(&self) -> i64 {
        self.0.as_millisecond()
    }

    /// Whether `now` is past the deadline.
    #[must_use]
    pub fn is_expired(&self, now: Timestamp) -> bool {
        now > self.0
    }
}

/// The id and deadline of one mutating node request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationContext {
    id: OperationId,
    deadline: OperationDeadline,
}

impl OperationContext {
    /// Build a context from a validated id and deadline.
    #[must_use]
    pub fn new(id: OperationId, deadline: OperationDeadline) -> Self {
        Self { id, deadline }
    }

    /// The operation id.
    #[must_use]
    pub fn id(&self) -> &OperationId {
        &self.id
    }

    /// The instant after which the operation must not start.
    #[must_use]
    pub fn deadline(&self) -> OperationDeadline {
        self.deadline
    }
}

/// The SHA-256 digest of a mutation's payload.
#[must_use]
pub fn payload_digest(payload: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(payload);
    let mut out = [0_u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// What a completed operation produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationOutcome {
    /// The operation succeeded, carrying the encoded terminal response.
    Succeeded {
        /// The protocol response bytes the caller receives on replay.
        response: Vec<u8>,
    },
    /// The operation failed, carrying the failure the caller sees on replay.
    Failed {
        /// The failure text, in the transport's own encoding.
        message: String,
    },
}

/// One recorded operation outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationRecord {
    id: OperationId,
    payload_digest: [u8; 32],
    outcome: OperationOutcome,
    recorded_at: Timestamp,
}

impl OperationRecord {
    /// Build a record for a completed operation.
    #[must_use]
    pub fn new(
        id: OperationId,
        payload_digest: [u8; 32],
        outcome: OperationOutcome,
        recorded_at: Timestamp,
    ) -> Self {
        Self {
            id,
            payload_digest,
            outcome,
            recorded_at,
        }
    }

    /// The recorded operation id.
    #[must_use]
    pub fn id(&self) -> &OperationId {
        &self.id
    }

    /// The digest of the payload the operation ran with.
    #[must_use]
    pub fn payload_digest(&self) -> [u8; 32] {
        self.payload_digest
    }

    /// The recorded terminal outcome.
    #[must_use]
    pub fn outcome(&self) -> &OperationOutcome {
        &self.outcome
    }

    /// When the outcome was recorded.
    #[must_use]
    pub fn recorded_at(&self) -> Timestamp {
        self.recorded_at
    }
}

/// What the ledger decides when a mutation arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Begin {
    /// The id is unseen and the caller may run the work.
    Proceed,
    /// The id already completed with this payload; return the recorded outcome.
    Replay(OperationOutcome),
}

/// Why an operation could not begin or be recorded.
#[derive(Debug, thiserror::Error)]
pub enum OperationError {
    /// The request arrived after its deadline.
    #[error("the operation deadline has passed")]
    Expired,
    /// The id was already used with a different payload.
    #[error("the operation id was already used with a different payload")]
    PayloadConflict,
    /// A duplicate with the same payload arrived while the operation is running.
    #[error("the operation is still in progress")]
    InProgress,
    /// The operation id or deadline was malformed.
    #[error("invalid operation: {0}")]
    Invalid(String),
    /// The backing store could not be read or written.
    #[error("operation ledger storage failed: {0}")]
    Storage(String),
}

/// Where completed operation records are persisted.
pub trait OperationStore: Send + Sync {
    /// Load every persisted record.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Storage`] when the store cannot be read or
    /// holds unreadable data.
    fn load(&self) -> Result<Vec<OperationRecord>, OperationError>;

    /// Replace the persisted records with `records`.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Storage`] when the store cannot be written.
    fn persist(&self, records: &[OperationRecord]) -> Result<(), OperationError>;
}

/// An [`OperationStore`] that keeps records in process memory.
#[derive(Debug, Default)]
pub struct InMemoryOperationStore {
    records: Mutex<Vec<OperationRecord>>,
}

impl InMemoryOperationStore {
    /// Build an empty in-memory store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl OperationStore for InMemoryOperationStore {
    fn load(&self) -> Result<Vec<OperationRecord>, OperationError> {
        Ok(self
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn persist(&self, records: &[OperationRecord]) -> Result<(), OperationError> {
        *self.records.lock().unwrap_or_else(PoisonError::into_inner) = records.to_vec();
        Ok(())
    }
}

/// An [`OperationStore`] backed by a JSON file written atomically.
///
/// [`FileOperationStore::open`] reads the file so deduplication survives an
/// agent restart. Each write goes to a temporary file that is fsynced, renamed
/// over the destination, and followed by a directory fsync.
#[derive(Debug)]
pub struct FileOperationStore {
    path: PathBuf,
    records: Mutex<Vec<OperationRecord>>,
}

impl FileOperationStore {
    /// Open the store at `path`, loading any records already written there.
    ///
    /// A missing file is an empty store.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Storage`] when the file exists but cannot be
    /// read or parsed.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, OperationError> {
        let path = path.into();
        let records = read_records(&path)?;
        Ok(Self {
            path,
            records: Mutex::new(records),
        })
    }

    /// The file backing this store.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl OperationStore for FileOperationStore {
    fn load(&self) -> Result<Vec<OperationRecord>, OperationError> {
        Ok(self
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn persist(&self, records: &[OperationRecord]) -> Result<(), OperationError> {
        let stored: Vec<StoredRecord> = records.iter().map(StoredRecord::from_record).collect();
        let bytes = serde_json::to_vec_pretty(&stored).map_err(|error| {
            OperationError::Storage(format!("encoding operation records: {error}"))
        })?;
        write_atomic(&self.path, &bytes)?;
        *self.records.lock().unwrap_or_else(PoisonError::into_inner) = records.to_vec();
        Ok(())
    }
}

/// The operation deduplication ledger.
///
/// `begin` decides whether a mutation may run, and `complete` records its
/// terminal outcome durably. The in-flight marker lives in memory only: a
/// process restart forgets unfinished operations so a retry can run again.
pub struct OperationLedger {
    store: Arc<dyn OperationStore>,
    retention: SignedDuration,
    state: Mutex<LedgerState>,
}

#[derive(Default)]
struct LedgerState {
    records: BTreeMap<OperationId, OperationRecord>,
    in_flight: BTreeMap<OperationId, [u8; 32]>,
}

impl OperationLedger {
    /// Build an in-memory ledger with the default retention window.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            store: Arc::new(InMemoryOperationStore::new()),
            retention: default_retention(),
            state: Mutex::new(LedgerState::default()),
        }
    }

    /// Build a ledger over `store`, loading the records it already holds.
    ///
    /// # Errors
    ///
    /// Returns the store's load failure.
    pub fn with_store(store: Arc<dyn OperationStore>) -> Result<Self, OperationError> {
        Self::with_store_and_retention(store, default_retention())
    }

    /// Build a ledger over `store` with an explicit retention window.
    ///
    /// # Errors
    ///
    /// Returns the store's load failure.
    pub fn with_store_and_retention(
        store: Arc<dyn OperationStore>,
        retention: SignedDuration,
    ) -> Result<Self, OperationError> {
        let mut records = BTreeMap::new();
        for record in store.load()? {
            records.insert(record.id.clone(), record);
        }
        Ok(Self {
            store,
            retention,
            state: Mutex::new(LedgerState {
                records,
                in_flight: BTreeMap::new(),
            }),
        })
    }

    /// Build a ledger over the durable file at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Storage`] when the file cannot be opened or
    /// parsed.
    pub fn open_file(path: impl Into<PathBuf>) -> Result<Self, OperationError> {
        let store = FileOperationStore::open(path)?;
        Self::with_store(Arc::new(store))
    }

    /// Replace the retention window used to prune completed records.
    #[must_use]
    pub fn with_retention(mut self, retention: SignedDuration) -> Self {
        self.retention = retention;
        self
    }

    /// Decide whether a mutation may run.
    ///
    /// Refuses an expired deadline without recording anything, replays the
    /// recorded outcome for a completed id with the same payload, rejects a
    /// changed payload for a seen id, and rejects a duplicate that is still in
    /// flight. An unseen id is marked in flight and returns [`Begin::Proceed`].
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Expired`], [`OperationError::PayloadConflict`],
    /// [`OperationError::InProgress`], or [`OperationError::Storage`].
    pub fn begin(
        &self,
        context: &OperationContext,
        payload_digest: [u8; 32],
        now: Timestamp,
    ) -> Result<Begin, OperationError> {
        if context.deadline().is_expired(now) {
            return Err(OperationError::Expired);
        }

        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);

        let retired: Vec<OperationId> = state
            .records
            .iter()
            .filter(|(_, record)| self.is_retired(record, now))
            .map(|(id, _)| id.clone())
            .collect();
        if !retired.is_empty() {
            let mut records = state.records.clone();
            for id in &retired {
                records.remove(id);
            }
            self.persist(&records)?;
            state.records = records;
        }

        if let Some(record) = state.records.get(context.id()) {
            if record.payload_digest() != payload_digest {
                return Err(OperationError::PayloadConflict);
            }
            return Ok(Begin::Replay(record.outcome().clone()));
        }

        if let Some(in_flight_digest) = state.in_flight.get(context.id()) {
            if *in_flight_digest != payload_digest {
                return Err(OperationError::PayloadConflict);
            }
            return Err(OperationError::InProgress);
        }

        state.in_flight.insert(context.id().clone(), payload_digest);
        Ok(Begin::Proceed)
    }

    /// Record the terminal outcome of an operation that was begun.
    ///
    /// # Errors
    ///
    /// Returns [`OperationError::Invalid`] when the id is not in flight, or
    /// [`OperationError::Storage`] when the store cannot be written.
    pub fn complete(
        &self,
        id: &OperationId,
        outcome: OperationOutcome,
        now: Timestamp,
    ) -> Result<(), OperationError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(payload_digest) = state.in_flight.get(id).copied() else {
            return Err(OperationError::Invalid(
                "the operation is not in progress".to_owned(),
            ));
        };

        let mut records = state.records.clone();
        records.retain(|_, record| !self.is_retired(record, now));
        records.insert(
            id.clone(),
            OperationRecord::new(id.clone(), payload_digest, outcome, now),
        );

        if let Err(error) = self.persist(&records) {
            state.in_flight.remove(id);
            return Err(error);
        }

        state.records = records;
        state.in_flight.remove(id);
        Ok(())
    }

    fn is_retired(&self, record: &OperationRecord, now: Timestamp) -> bool {
        record.recorded_at() + self.retention <= now
    }

    fn persist(
        &self,
        records: &BTreeMap<OperationId, OperationRecord>,
    ) -> Result<(), OperationError> {
        let ordered: Vec<OperationRecord> = records.values().cloned().collect();
        self.store.persist(&ordered)
    }
}

fn default_retention() -> SignedDuration {
    SignedDuration::from_secs(DEFAULT_RETENTION_SECONDS)
}

/// Run the [`OperationLedger`] contract against one backing implementation.
///
/// `open` returns a fresh ledger over the same durable backing store, so the
/// suite checks that deduplication survives reopening the store as well as the
/// in-memory behaviour.
///
/// # Panics
///
/// Panics when the ledger under test breaks the contract.
pub fn run_operation_ledger_contract<F>(open: F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    contract_replay_survives_reopen(&open);
    contract_changed_payload_conflicts(&open);
    contract_expired_operation_is_refused(&open);
    contract_failed_outcome_is_replayed(&open);
    contract_in_progress_duplicate_is_rejected(&open);
    contract_prunes_records_after_retention(&open);
}

fn at(unix_ms: i64) -> Timestamp {
    Timestamp::from_millisecond(unix_ms).expect("a valid test instant")
}

fn context(id: &str, deadline_unix_ms: i64) -> OperationContext {
    OperationContext::new(
        OperationId::parse(id).expect("a valid operation id"),
        OperationDeadline::from_unix_ms(deadline_unix_ms).expect("a valid deadline"),
    )
}

fn contract_replay_survives_reopen<F>(open: &F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    let base = 1_800_000_000_000_i64;
    let now = at(base);
    let ctx = context("contract-replay", base + 60_000);
    let digest = payload_digest(b"create server-1");

    let ledger = open();
    assert_eq!(
        ledger
            .begin(&ctx, digest, now)
            .expect("a fresh operation proceeds"),
        Begin::Proceed
    );
    ledger
        .complete(
            ctx.id(),
            OperationOutcome::Succeeded {
                response: b"created".to_vec(),
            },
            now,
        )
        .expect("the outcome is recorded");

    let reopened = open();
    assert_eq!(
        reopened
            .begin(&ctx, digest, at(base + 1_000))
            .expect("a retry is answered from the record"),
        Begin::Replay(OperationOutcome::Succeeded {
            response: b"created".to_vec(),
        })
    );
}

fn contract_changed_payload_conflicts<F>(open: &F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    let base = 1_800_000_000_000_i64;
    let now = at(base);
    let ctx = context("contract-conflict", base + 60_000);
    let ledger = open();

    assert_eq!(
        ledger
            .begin(&ctx, payload_digest(b"first"), now)
            .expect("a fresh operation proceeds"),
        Begin::Proceed
    );
    ledger
        .complete(
            ctx.id(),
            OperationOutcome::Succeeded { response: vec![1] },
            now,
        )
        .expect("the outcome is recorded");

    let conflict = ledger
        .begin(&ctx, payload_digest(b"second"), now)
        .expect_err("a changed payload is a conflict");
    assert!(
        matches!(conflict, OperationError::PayloadConflict),
        "{conflict}"
    );
}

fn contract_expired_operation_is_refused<F>(open: &F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    let base = 1_800_000_000_000_i64;
    let now = at(base);
    let ledger = open();

    let expired = context("contract-expired", base - 1);
    let expired_error = ledger
        .begin(&expired, payload_digest(b"late"), now)
        .expect_err("an expired deadline is refused");
    assert!(
        matches!(expired_error, OperationError::Expired),
        "{expired_error}"
    );

    // The refused request left no record behind: the same id can run later.
    let live = context("contract-expired", base + 60_000);
    assert_eq!(
        ledger
            .begin(&live, payload_digest(b"late"), now)
            .expect("the refused id was not recorded"),
        Begin::Proceed
    );
    ledger
        .complete(
            live.id(),
            OperationOutcome::Succeeded { response: vec![] },
            now,
        )
        .expect("the outcome is recorded");
}

fn contract_failed_outcome_is_replayed<F>(open: &F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    let base = 1_800_000_000_000_i64;
    let now = at(base);
    let ctx = context("contract-failed", base + 60_000);
    let digest = payload_digest(b"power");
    let ledger = open();

    assert_eq!(
        ledger
            .begin(&ctx, digest, now)
            .expect("a fresh operation proceeds"),
        Begin::Proceed
    );
    ledger
        .complete(
            ctx.id(),
            OperationOutcome::Failed {
                message: "boom".to_owned(),
            },
            now,
        )
        .expect("the failure is recorded");

    let reopened = open();
    assert_eq!(
        reopened
            .begin(&ctx, digest, at(base + 1_000))
            .expect("a retry replays the recorded failure"),
        Begin::Replay(OperationOutcome::Failed {
            message: "boom".to_owned(),
        })
    );
}

fn contract_in_progress_duplicate_is_rejected<F>(open: &F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    let base = 1_800_000_000_000_i64;
    let now = at(base);
    let ctx = context("contract-in-flight", base + 60_000);
    let digest = payload_digest(b"resize");
    let ledger = open();

    assert_eq!(
        ledger
            .begin(&ctx, digest, now)
            .expect("a fresh operation proceeds"),
        Begin::Proceed
    );

    let duplicate = ledger
        .begin(&ctx, digest, now)
        .expect_err("a duplicate while in flight is rejected");
    assert!(
        matches!(duplicate, OperationError::InProgress),
        "{duplicate}"
    );

    let changed = ledger
        .begin(&ctx, payload_digest(b"other"), now)
        .expect_err("a changed payload while in flight conflicts");
    assert!(
        matches!(changed, OperationError::PayloadConflict),
        "{changed}"
    );

    ledger
        .complete(
            ctx.id(),
            OperationOutcome::Succeeded { response: vec![2] },
            now,
        )
        .expect("the outcome is recorded");
}

fn contract_prunes_records_after_retention<F>(open: &F)
where
    F: Fn() -> Arc<OperationLedger>,
{
    let base = 1_800_000_000_000_i64;
    let now = at(base);
    let day_ms = DEFAULT_RETENTION_SECONDS * 1_000;
    let ctx = context("contract-retention", base + 2 * day_ms);
    let old = payload_digest(b"old");
    let fresh = payload_digest(b"new");
    let ledger = open();

    assert_eq!(
        ledger
            .begin(&ctx, old, now)
            .expect("a fresh operation proceeds"),
        Begin::Proceed
    );
    ledger
        .complete(
            ctx.id(),
            OperationOutcome::Succeeded { response: vec![7] },
            now,
        )
        .expect("the outcome is recorded");

    let inside = at(base + day_ms - 60_000);
    assert_eq!(
        open()
            .begin(&ctx, old, inside)
            .expect("a record inside retention still replays"),
        Begin::Replay(OperationOutcome::Succeeded { response: vec![7] })
    );

    let after = at(base + day_ms + 60_000);
    let pruned = open();
    assert_eq!(
        pruned
            .begin(&ctx, fresh, after)
            .expect("a record past retention is forgotten"),
        Begin::Proceed
    );
    assert_eq!(
        open()
            .begin(&ctx, fresh, after)
            .expect("the pruned record stays gone after reopening"),
        Begin::Proceed
    );
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredRecord {
    id: String,
    payload_digest: Vec<u8>,
    outcome: StoredOutcome,
    recorded_at_unix_ms: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StoredOutcome {
    Succeeded { response: Vec<u8> },
    Failed { message: String },
}

impl StoredRecord {
    fn from_record(record: &OperationRecord) -> Self {
        let outcome = match record.outcome() {
            OperationOutcome::Succeeded { response } => StoredOutcome::Succeeded {
                response: response.clone(),
            },
            OperationOutcome::Failed { message } => StoredOutcome::Failed {
                message: message.clone(),
            },
        };
        Self {
            id: record.id().as_str().to_owned(),
            payload_digest: record.payload_digest().to_vec(),
            outcome,
            recorded_at_unix_ms: record.recorded_at().as_millisecond(),
        }
    }

    fn into_record(self) -> Result<OperationRecord, OperationError> {
        let id = OperationId::parse(self.id)?;
        let payload_digest: [u8; 32] = self.payload_digest.try_into().map_err(|_| {
            OperationError::Storage("a stored payload digest is not 32 bytes".to_owned())
        })?;
        let recorded_at =
            Timestamp::from_millisecond(self.recorded_at_unix_ms).map_err(|error| {
                OperationError::Storage(format!("a stored timestamp is invalid: {error}"))
            })?;
        let outcome = match self.outcome {
            StoredOutcome::Succeeded { response } => OperationOutcome::Succeeded { response },
            StoredOutcome::Failed { message } => OperationOutcome::Failed { message },
        };
        Ok(OperationRecord::new(
            id,
            payload_digest,
            outcome,
            recorded_at,
        ))
    }
}

fn read_records(path: &Path) -> Result<Vec<OperationRecord>, OperationError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(OperationError::Storage(format!(
                "reading {}: {error}",
                path.display()
            )));
        }
    };
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let stored: Vec<StoredRecord> = serde_json::from_slice(&bytes)
        .map_err(|error| OperationError::Storage(format!("parsing {}: {error}", path.display())))?;
    stored.into_iter().map(StoredRecord::into_record).collect()
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), OperationError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| {
        OperationError::Storage(format!("creating {}: {error}", parent.display()))
    })?;

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("operations");
    let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".{file_name}.{}.{nonce}.tmp", std::process::id()));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp);
        return Err(OperationError::Storage(format!(
            "writing {}: {error}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_ids_reject_blank_and_overlong_values() {
        assert!(OperationId::parse("").is_err());
        assert!(OperationId::parse("   ").is_err());
        assert!(OperationId::parse("x".repeat(MAX_OPERATION_ID_LEN + 1)).is_err());
        assert_eq!(
            OperationId::parse("x".repeat(MAX_OPERATION_ID_LEN))
                .expect("the limit is accepted")
                .as_str()
                .len(),
            MAX_OPERATION_ID_LEN
        );
    }

    #[test]
    fn deadlines_expire_only_after_the_instant() {
        let base = 1_800_000_000_000_i64;
        let deadline = OperationDeadline::from_unix_ms(base).expect("a valid deadline");
        assert!(!deadline.is_expired(at(base)));
        assert!(deadline.is_expired(at(base + 1)));
        assert!(!deadline.is_expired(at(base - 1)));
        assert_eq!(deadline.as_unix_ms(), base);
    }

    #[test]
    fn payload_digest_is_the_sha256_of_the_bytes() {
        use std::fmt::Write as _;

        let digest = payload_digest(b"abc");
        let mut hex = String::with_capacity(64);
        for byte in digest {
            let _ = write!(hex, "{byte:02x}");
        }
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
