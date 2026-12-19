//! `LogService`: lists, tails, downloads, deletes, and uploads panel log files.

use std::sync::Arc;

use domain_ops::{LogFileName, PanelLogFile, PanelLogStore, PanelLogUploader};
use leaf_kernel::error::DomainError;

/// How many tail lines a request gets when it does not ask for a count.
pub const DEFAULT_TAIL_LINES: usize = 200;
/// The most tail lines one request may ask for.
pub const MAX_TAIL_LINES: usize = 1000;

/// The ports the panel log service reads and uploads through.
pub struct LogPorts {
    /// The panel log files.
    pub store: Arc<dyn PanelLogStore>,
    /// The support endpoint that accepts uploaded logs.
    pub uploader: Arc<dyn PanelLogUploader>,
}

/// The panel log files as the viewer exposes them.
pub struct LogService {
    ports: LogPorts,
}

/// A tail of one panel log file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTail {
    name: LogFileName,
    lines: Vec<String>,
}

impl LogTail {
    /// The file name.
    #[must_use]
    pub fn name(&self) -> &LogFileName {
        &self.name
    }

    /// The selected lines, oldest first.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Consume the tail into its file name and lines.
    #[must_use]
    pub fn into_parts(self) -> (LogFileName, Vec<String>) {
        (self.name, self.lines)
    }
}

/// One downloaded panel log file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogDownload {
    name: LogFileName,
    contents: Vec<u8>,
}

impl LogDownload {
    /// The file name.
    #[must_use]
    pub fn name(&self) -> &LogFileName {
        &self.name
    }

    /// The file contents.
    #[must_use]
    pub fn contents(&self) -> &[u8] {
        &self.contents
    }

    /// Consume the download into its file name and contents.
    #[must_use]
    pub fn into_parts(self) -> (LogFileName, Vec<u8>) {
        (self.name, self.contents)
    }
}

/// The result of uploading one panel log file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogUpload {
    name: LogFileName,
    url: String,
}

impl LogUpload {
    /// The uploaded file name.
    #[must_use]
    pub fn name(&self) -> &LogFileName {
        &self.name
    }

    /// The link the support endpoint returned.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Consume the upload into its file name and link.
    #[must_use]
    pub fn into_parts(self) -> (LogFileName, String) {
        (self.name, self.url)
    }
}

impl LogService {
    /// Assemble the service over its ports.
    #[must_use]
    pub fn new(ports: LogPorts) -> Self {
        Self { ports }
    }

    /// List every panel log file with its size and level counts.
    ///
    /// # Errors
    ///
    /// Propagates the store's failure.
    pub async fn list(&self) -> Result<Vec<PanelLogFile>, DomainError> {
        self.ports.store.list().await
    }

    /// The most recent `lines` lines of `name`, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a bad file name or line count,
    /// and propagates the store's failure.
    pub async fn tail(&self, name: &str, lines: Option<usize>) -> Result<LogTail, DomainError> {
        let name = LogFileName::parse(name)?;
        let lines = lines.unwrap_or(DEFAULT_TAIL_LINES);
        if lines == 0 || lines > MAX_TAIL_LINES {
            return Err(DomainError::validation(
                "lines",
                "must be between 1 and 1000",
            ));
        }
        let lines = self.ports.store.tail(&name, lines).await?;
        Ok(LogTail { name, lines })
    }

    /// Download the complete contents of `name`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a bad file name and propagates
    /// the store's failure.
    pub async fn download(&self, name: &str) -> Result<LogDownload, DomainError> {
        let name = LogFileName::parse(name)?;
        let contents = self.ports.store.read(&name).await?;
        Ok(LogDownload { name, contents })
    }

    /// Delete the named log files, returning how many were removed.
    ///
    /// Every name is validated before any file is removed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an empty selection or bad file
    /// name, and propagates the store's failure.
    pub async fn delete(&self, names: &[String]) -> Result<u32, DomainError> {
        if names.is_empty() {
            return Err(DomainError::validation(
                "files",
                "select at least one log file",
            ));
        }
        let mut parsed = Vec::with_capacity(names.len());
        for name in names {
            parsed.push(LogFileName::parse(name)?);
        }
        self.ports.store.delete(&parsed).await
    }

    /// Upload `name` to the configured support endpoint and return its link.
    ///
    /// The file is only read; a failed upload leaves it unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a bad file name, propagates the
    /// store's failure, and returns [`DomainError::Unavailable`] when the
    /// endpoint fails or returns no link.
    pub async fn upload(&self, name: &str) -> Result<LogUpload, DomainError> {
        let name = LogFileName::parse(name)?;
        let contents = self.ports.store.read(&name).await?;
        let url = self.ports.uploader.upload(&name, &contents).await?;
        if url.trim().is_empty() {
            return Err(DomainError::unavailable("the support endpoint"));
        }
        Ok(LogUpload { name, url })
    }
}
