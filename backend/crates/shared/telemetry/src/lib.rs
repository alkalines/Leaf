//! tracing initialisation shared by every binary.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

/// A bounded in-memory copy of recent log lines.
#[derive(Debug)]
pub struct LogBuffer {
    lines: Mutex<VecDeque<String>>,
    capacity: usize,
}

impl LogBuffer {
    /// A buffer that keeps at most `capacity` recent lines.
    #[must_use]
    pub fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            lines: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity: capacity.max(1),
        })
    }

    /// The retained lines, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a previous panic poisoned the log buffer lock.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.lines
            .lock()
            .expect("the log buffer is not poisoned")
            .iter()
            .cloned()
            .collect()
    }

    fn push(&self, line: String) {
        let mut lines = self.lines.lock().expect("the log buffer is not poisoned");
        if lines.len() == self.capacity {
            lines.pop_front();
        }
        lines.push_back(line);
    }
}

struct TeeWriter {
    buffer: Option<Arc<LogBuffer>>,
    file: Option<Arc<Mutex<File>>>,
    pending: Vec<u8>,
}

impl Write for TeeWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = io::stdout().write(bytes)?;
        if let Some(file) = &self.file {
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            file.write_all(&bytes[..written])?;
        }
        if let Some(buffer) = &self.buffer {
            self.pending.extend_from_slice(&bytes[..written]);
            while let Some(index) = self.pending.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=index).collect();
                let text = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
                buffer.push(text.into_owned());
            }
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &self.file {
            file.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .flush()?;
        }
        io::stdout().flush()
    }
}

impl Drop for TeeWriter {
    fn drop(&mut self) {
        if let Some(buffer) = &self.buffer
            && !self.pending.is_empty()
        {
            let text = String::from_utf8_lossy(&self.pending).into_owned();
            buffer.push(text);
        }
    }
}

#[derive(Clone)]
struct TeeMakeWriter {
    buffer: Option<Arc<LogBuffer>>,
    file: Option<Arc<Mutex<File>>>,
}

impl<'a> MakeWriter<'a> for TeeMakeWriter {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> Self::Writer {
        TeeWriter {
            buffer: self.buffer.clone(),
            file: self.file.clone(),
            pending: Vec::new(),
        }
    }
}

/// Install the tracing subscriber the binaries log through.
///
/// The filter comes from `RUST_LOG`, defaulting to `info` for the panel and
/// `warn` for its dependencies, so a normal run is quiet without configuration.
pub fn init() {
    install(None, None);
}

/// Install the tracing subscriber and keep the most recent `capacity` lines.
///
/// The node agent uses the buffer to include recent log lines in diagnostics.
#[must_use]
pub fn init_capturing(capacity: usize) -> Arc<LogBuffer> {
    let buffer = LogBuffer::new(capacity);
    install(Some(Arc::clone(&buffer)), None);
    buffer
}

/// Install the tracing subscriber and append every line to
/// `<directory>/<file_name>`.
///
/// The panel binaries write their log files here so the log viewer can list,
/// tail, download, and delete them. The directory is created when missing.
///
/// # Errors
///
/// Returns the filesystem error when the directory cannot be created or the
/// log file cannot be opened for appending.
pub fn init_writing(directory: impl AsRef<Path>, file_name: &str) -> io::Result<()> {
    let directory = directory.as_ref();
    fs::create_dir_all(directory)?;
    let path = directory.join(file_name);
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    install(None, Some(Arc::new(Mutex::new(file))));
    Ok(())
}

fn install(buffer: Option<Arc<LogBuffer>>, file: Option<Arc<Mutex<File>>>) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,hyper=warn,sqlx=warn,sea_orm=warn"));

    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_ansi(false)
        .compact();

    if buffer.is_none() && file.is_none() {
        builder.init();
    } else {
        builder.with_writer(TeeMakeWriter { buffer, file }).init();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_buffer_keeps_the_most_recent_lines() {
        let buffer = LogBuffer::new(2);
        buffer.push("one".to_owned());
        buffer.push("two".to_owned());
        buffer.push("three".to_owned());

        assert_eq!(buffer.lines(), ["two", "three"]);
    }

    #[test]
    fn the_file_writer_appends_lines_to_the_log_file() {
        let directory = std::env::temp_dir().join(format!("leaf-telemetry-{}", std::process::id()));
        fs::create_dir_all(&directory).expect("a temporary directory");
        let path = directory.join("panel.log");
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("a temporary log file");
        let buffer = LogBuffer::new(4);
        let make = TeeMakeWriter {
            buffer: Some(Arc::clone(&buffer)),
            file: Some(Arc::new(Mutex::new(file))),
        };
        let mut writer = make.make_writer();

        writer
            .write_all(b"2026-12-18T10:00:00Z  INFO leaf: started\n")
            .expect("writes the line");
        writer.flush().expect("flushes");

        let text = fs::read_to_string(&path).expect("reads the log file");
        assert!(text.contains("INFO leaf: started"), "{text}");
        assert_eq!(buffer.lines().len(), 1);
        fs::remove_dir_all(&directory).expect("removes the temporary directory");
    }
}
