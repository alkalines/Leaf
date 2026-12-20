//! In-memory console scrollback kept per server.
//!
//! The node streams console output live and does not replay what came before a
//! client connects. The panel keeps the most recent bytes of each server's
//! console so a reloaded or newly opened console shows the tail of the session
//! instead of starting empty.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};

use leaf_kernel::id::ServerId;

use crate::service::ServerService;

/// The most recent console bytes kept for one server.
const BYTES_PER_SERVER: usize = 128 * 1024;
/// The most servers whose scrollback is kept at once.
const SERVERS: usize = 256;

static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);

/// Bounded per-server console scrollback.
#[derive(Default)]
pub(crate) struct ConsoleScrollback {
    buffers: BTreeMap<ServerId, VecDeque<u8>>,
    /// Server ids from least to most recently written.
    order: VecDeque<ServerId>,
    /// The connection that records each server's output, so two open consoles
    /// do not store every line twice.
    recorders: BTreeMap<ServerId, u64>,
}

impl ConsoleScrollback {
    /// Register a console connection for the server. The first connection
    /// records the server's output into the scrollback.
    pub fn register(&mut self, id: ServerId) -> u64 {
        let connection = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
        self.recorders.entry(id).or_insert(connection);
        connection
    }

    /// Release a console connection. When the recording connection leaves, the
    /// next connection to report output takes over.
    pub fn unregister(&mut self, id: ServerId, connection: u64) {
        if self.recorders.get(&id) == Some(&connection) {
            self.recorders.remove(&id);
        }
    }

    /// Append output to the server's scrollback, keeping the most recent bytes.
    /// Only the recording connection appends, so a second open console does not
    /// duplicate every line.
    pub fn append(&mut self, id: ServerId, connection: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }

        let recorder = *self.recorders.entry(id).or_insert(connection);
        if recorder != connection {
            return;
        }

        if self.buffers.contains_key(&id) {
            if let Some(position) = self.order.iter().position(|candidate| *candidate == id) {
                self.order.remove(position);
            }
        } else {
            if self.buffers.len() >= SERVERS
                && let Some(oldest) = self.order.pop_front()
            {
                self.buffers.remove(&oldest);
            }
            self.buffers.insert(id, VecDeque::new());
        }
        self.order.push_back(id);

        let buffer = self.buffers.entry(id).or_default();
        if bytes.len() >= BYTES_PER_SERVER {
            buffer.clear();
            buffer.extend(&bytes[bytes.len() - BYTES_PER_SERVER..]);
            return;
        }
        let overflow = (buffer.len() + bytes.len()).saturating_sub(BYTES_PER_SERVER);
        if overflow > 0 {
            buffer.drain(..overflow);
        }
        buffer.extend(bytes);
    }

    /// The server's recent output, oldest first.
    pub fn read(&self, id: ServerId) -> Vec<u8> {
        self.buffers
            .get(&id)
            .map_or_else(Vec::new, |buffer| buffer.iter().copied().collect())
    }
}

impl ServerService {
    /// Register a console connection for the server, returning its id.
    ///
    /// # Panics
    ///
    /// Panics when the scrollback lock was poisoned by a panicking thread.
    pub fn register_console(&self, id: ServerId) -> u64 {
        let mut scrollback = self
            .scrollback
            .lock()
            .expect("no task panics while holding it");
        scrollback.register(id)
    }

    /// Release a console connection.
    ///
    /// # Panics
    ///
    /// Panics when the scrollback lock was poisoned by a panicking thread.
    pub fn unregister_console(&self, id: ServerId, connection: u64) {
        let mut scrollback = self
            .scrollback
            .lock()
            .expect("no task panics while holding it");
        scrollback.unregister(id, connection);
    }

    /// Append console output to the server's scrollback when this connection
    /// records it.
    ///
    /// # Panics
    ///
    /// Panics when the scrollback lock was poisoned by a panicking thread.
    pub fn record_console_output(&self, id: ServerId, connection: u64, bytes: &[u8]) {
        let mut scrollback = self
            .scrollback
            .lock()
            .expect("no task panics while holding it");
        scrollback.append(id, connection, bytes);
    }

    /// The server's recent console output, oldest first.
    ///
    /// # Panics
    ///
    /// Panics when the scrollback lock was poisoned by a panicking thread.
    #[must_use]
    pub fn console_scrollback(&self, id: ServerId) -> Vec<u8> {
        let scrollback = self
            .scrollback
            .lock()
            .expect("no task panics while holding it");
        scrollback.read(id)
    }
}

#[cfg(test)]
mod tests {
    use super::{BYTES_PER_SERVER, ConsoleScrollback, SERVERS};
    use leaf_kernel::id::ServerId;

    #[test]
    fn keeps_only_the_most_recent_bytes() {
        let mut scrollback = ConsoleScrollback::default();
        let id = ServerId::new();
        let connection = scrollback.register(id);

        scrollback.append(id, connection, &vec![b'a'; BYTES_PER_SERVER]);
        scrollback.append(id, connection, b"tail");

        let read = scrollback.read(id);
        assert_eq!(read.len(), BYTES_PER_SERVER);
        assert_eq!(&read[read.len() - 4..], b"tail");
    }

    #[test]
    fn keeps_only_the_most_recent_servers() {
        let mut scrollback = ConsoleScrollback::default();
        let ids: Vec<_> = (0..=SERVERS).map(|_| ServerId::new()).collect();
        for &id in &ids {
            let connection = scrollback.register(id);
            scrollback.append(id, connection, b"x");
        }

        assert_eq!(scrollback.read(ids[0]), Vec::<u8>::new());
        assert_eq!(scrollback.read(ids[1]), b"x");
        assert_eq!(scrollback.read(ids[SERVERS]), b"x");
    }

    #[test]
    fn a_second_connection_does_not_record_the_same_output_twice() {
        let mut scrollback = ConsoleScrollback::default();
        let id = ServerId::new();
        let first = scrollback.register(id);
        let second = scrollback.register(id);

        scrollback.append(id, first, b"line\n");
        scrollback.append(id, second, b"line\n");

        assert_eq!(scrollback.read(id), b"line\n");
    }

    #[test]
    fn another_connection_takes_over_when_the_recorder_leaves() {
        let mut scrollback = ConsoleScrollback::default();
        let id = ServerId::new();
        let first = scrollback.register(id);
        let second = scrollback.register(id);

        scrollback.unregister(id, first);
        scrollback.append(id, second, b"next\n");

        assert_eq!(scrollback.read(id), b"next\n");
    }
}
