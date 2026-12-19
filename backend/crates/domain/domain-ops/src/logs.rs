//! Panel log files: validated names, level counts, and the store and upload
//! ports the viewer reads through.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The longest panel log file name the viewer accepts, in bytes.
const MAX_LOG_FILE_NAME_BYTES: usize = 128;

/// A validated panel log file name.
///
/// A name is a single path component ending in `.log`: no directory separator,
/// no `..`, and only ASCII letters, digits, `.`, `_`, and `-`. Parsing at the
/// boundary keeps every store operation inside its log directory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LogFileName(String);

impl LogFileName {
    /// Validate `value` as a plain `.log` file name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is empty, too long,
    /// hidden, lacks the `.log` suffix, or contains a path or unusual character.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let valid = !value.is_empty()
            && value.len() <= MAX_LOG_FILE_NAME_BYTES
            && !value.starts_with('.')
            && value.strip_suffix(".log").is_some()
            && !value.contains("..")
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
        if !valid {
            return Err(DomainError::validation(
                "file",
                "must be a plain .log file name",
            ));
        }
        Ok(Self(value.to_owned()))
    }

    /// The file name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for LogFileName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// How many lines of each level a panel log file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LogLevelCounts {
    /// Lines logged at trace level.
    pub trace: u64,
    /// Lines logged at debug level.
    pub debug: u64,
    /// Lines logged at info level.
    pub info: u64,
    /// Lines logged at warning level.
    pub warning: u64,
    /// Lines logged at error level.
    pub error: u64,
}

impl LogLevelCounts {
    /// Count the levels in a whole log text.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut counts = Self::default();
        for line in text.lines() {
            counts.observe(line);
        }
        counts
    }

    /// Count one log line.
    pub fn observe(&mut self, line: &str) {
        let Some(level) = line_level(line) else {
            return;
        };
        let counter = match level {
            LogLevel::Trace => &mut self.trace,
            LogLevel::Debug => &mut self.debug,
            LogLevel::Info => &mut self.info,
            LogLevel::Warning => &mut self.warning,
            LogLevel::Error => &mut self.error,
        };
        *counter = counter.saturating_add(1);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogLevel {
    Trace,
    Debug,
    Info,
    Warning,
    Error,
}

fn line_level(line: &str) -> Option<LogLevel> {
    // The tracing format puts the level among the first tokens: a timestamp,
    // then the level, then the target and message. Scanning only that prefix
    // keeps message words such as "info" from being counted as levels.
    line.split_whitespace().take(3).find_map(|token| {
        let word = token.trim_matches(|character: char| !character.is_ascii_alphabetic());
        if word.eq_ignore_ascii_case("trace") {
            Some(LogLevel::Trace)
        } else if word.eq_ignore_ascii_case("debug") {
            Some(LogLevel::Debug)
        } else if word.eq_ignore_ascii_case("info") {
            Some(LogLevel::Info)
        } else if word.eq_ignore_ascii_case("warn") || word.eq_ignore_ascii_case("warning") {
            Some(LogLevel::Warning)
        } else if word.eq_ignore_ascii_case("error") {
            Some(LogLevel::Error)
        } else {
            None
        }
    })
}

/// One panel log file with its size and level counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelLogFile {
    name: LogFileName,
    size_bytes: u64,
    level_counts: LogLevelCounts,
}

impl PanelLogFile {
    /// Build a listing entry for `name`.
    #[must_use]
    pub fn new(name: LogFileName, size_bytes: u64, level_counts: LogLevelCounts) -> Self {
        Self {
            name,
            size_bytes,
            level_counts,
        }
    }

    /// The file name.
    #[must_use]
    pub fn name(&self) -> &LogFileName {
        &self.name
    }

    /// The file size in bytes.
    #[must_use]
    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    /// The level counts across the file.
    #[must_use]
    pub fn level_counts(&self) -> LogLevelCounts {
        self.level_counts
    }
}

/// The panel's log files on disk.
#[async_trait]
pub trait PanelLogStore: Send + Sync {
    /// List every readable log file, sorted by name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the log directory cannot be
    /// read.
    async fn list(&self) -> Result<Vec<PanelLogFile>, DomainError>;

    /// Return the last `lines` lines of `name`, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the file does not exist and
    /// [`DomainError::Unavailable`] when it cannot be read.
    async fn tail(&self, name: &LogFileName, lines: usize) -> Result<Vec<String>, DomainError>;

    /// Read the complete contents of `name`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the file does not exist and
    /// [`DomainError::Unavailable`] when it cannot be read.
    async fn read(&self, name: &LogFileName) -> Result<Vec<u8>, DomainError>;

    /// Delete each existing file named in `names`, returning how many were
    /// removed.
    ///
    /// Missing files are ignored so deletion stays idempotent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when a file cannot be removed.
    async fn delete(&self, names: &[LogFileName]) -> Result<u32, DomainError>;
}

/// Uploads one panel log file to the configured support endpoint.
#[async_trait]
pub trait PanelLogUploader: Send + Sync {
    /// Upload `contents` for `name` and return the link the endpoint produced.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the endpoint is not
    /// configured, cannot be reached, refuses the upload, or returns no link.
    async fn upload(&self, name: &LogFileName, contents: &[u8]) -> Result<String, DomainError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_file_names_must_be_plain_log_files() {
        assert_eq!(
            LogFileName::parse("panel.log").expect("valid").as_str(),
            "panel.log"
        );
        assert!(LogFileName::parse("worker-2026_12.log").is_ok());

        for invalid in [
            "",
            ".hidden.log",
            "notes.txt",
            "../panel.log",
            "logs/panel.log",
            "panel.log.bak",
            "panel log.log",
        ] {
            assert!(
                LogFileName::parse(invalid).is_err(),
                "{invalid:?} should be rejected"
            );
        }
    }

    #[test]
    fn level_counts_read_the_tracing_level_prefix() {
        let text = concat!(
            "2026-12-18T10:00:00Z  INFO leaf_api: started\n",
            "2026-12-18T10:00:01Z DEBUG leaf_api: the info panel loaded\n",
            "2026-12-18T10:00:02Z  WARN leaf_api: slow\n",
            "2026-12-18T10:00:03Z ERROR leaf_api: failed\n",
            "2026-12-18T10:00:04Z TRACE leaf_api: frame\n",
            "plain text without a level\n",
        );

        let counts = LogLevelCounts::from_text(text);

        assert_eq!(counts.trace, 1);
        assert_eq!(counts.debug, 1);
        assert_eq!(counts.info, 1);
        assert_eq!(counts.warning, 1);
        assert_eq!(counts.error, 1);
    }
}
