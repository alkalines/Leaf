//! tracing initialisation shared by every binary.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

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
    buffer: Arc<LogBuffer>,
    pending: Vec<u8>,
}

impl Write for TeeWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = io::stdout().write(bytes)?;
        self.pending.extend_from_slice(&bytes[..written]);
        while let Some(index) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=index).collect();
            let text = String::from_utf8_lossy(&line[..line.len().saturating_sub(1)]);
            self.buffer.push(text.into_owned());
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

impl Drop for TeeWriter {
    fn drop(&mut self) {
        if !self.pending.is_empty() {
            let text = String::from_utf8_lossy(&self.pending).into_owned();
            self.buffer.push(text);
        }
    }
}

#[derive(Clone)]
struct TeeMakeWriter {
    buffer: Arc<LogBuffer>,
}

impl<'a> MakeWriter<'a> for TeeMakeWriter {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> Self::Writer {
        TeeWriter {
            buffer: Arc::clone(&self.buffer),
            pending: Vec::new(),
        }
    }
}

/// Install the tracing subscriber the binaries log through.
///
/// The filter comes from `RUST_LOG`, defaulting to `info` for the panel and
/// `warn` for its dependencies, so a normal run is quiet without configuration.
pub fn init() {
    install(None);
}

/// Install the tracing subscriber and keep the most recent `capacity` lines.
///
/// The node agent uses the buffer to include recent log lines in diagnostics.
#[must_use]
pub fn init_capturing(capacity: usize) -> Arc<LogBuffer> {
    let buffer = LogBuffer::new(capacity);
    install(Some(Arc::clone(&buffer)));
    buffer
}

fn install(buffer: Option<Arc<LogBuffer>>) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,hyper=warn,sqlx=warn,sea_orm=warn"));

    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact();

    match buffer {
        Some(buffer) => builder.with_writer(TeeMakeWriter { buffer }).init(),
        None => builder.init(),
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
}
