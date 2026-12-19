//! Audit ledger: immutable, hash-chained records of who changed what.

pub mod activity;
pub mod context;
pub mod entry;
pub mod event;
pub mod hash;
pub mod ports;
pub mod query;
pub mod redaction;

#[cfg(feature = "fakes")]
pub mod fakes;
pub use activity::{
    ActivityDraft, ActivityEntry, ActivityPage, ActivityQuery, ActivityScope,
    DEFAULT_ACTIVITY_LIMIT, DaemonActivityRecord,
};
pub use context::AuditContext;
pub use entry::{
    Actor, AuditDraft, AuditEntry, AuditSubject, FieldChange, SubjectType, field_changes,
};
pub use event::{
    AuditCategory, AuditEvent, AuditOutcome, AuditSource, AuthMethod, EventScope,
    parse_webhook_events,
};
pub use hash::{AuditIntegrityReport, compute_hash, verify_entries};
pub use ports::{
    AuditContract, AuditRepository, AuditSink, AuditTransaction, AuditUnitOfWork, run_contract,
};
pub use query::{
    AuditPage, AuditQuery, AuditScope, DEFAULT_QUERY_LIMIT, MAX_QUERY_LIMIT, OrganizationAuditRole,
};
pub use redaction::{
    DEFAULT_MAX_PROPERTY_BYTES, REDACTED_VALUE, bound_text, is_secret_key, redact_properties,
    redact_value,
};

#[cfg(all(feature = "fakes", test))]
mod contract_tests {
    use super::fakes::in_memory_contract;
    use super::ports::run_contract;

    #[tokio::test]
    async fn in_memory_audit_ports_honour_the_contract() {
        run_contract(|| async { in_memory_contract() }).await;
    }
}
