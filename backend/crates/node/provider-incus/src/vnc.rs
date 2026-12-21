//! QEMU VNC wiring for VMs: deterministic ports, the raw QEMU flags that
//! expose the VNC websocket and QMP socket, and the QMP password handshake.
//!
//! Incus' own VGA console is SPICE, not VNC. To give the panel a noVNC
//! websocket, the VM's QEMU is started with `-vnc ...,websocket=...`: the RFB
//! display, the VNC websocket, and QMP all bind loopback only. The panel never
//! dials the node directly; it reaches the loopback socket through the node
//! tunnel. The session password is set at connect time through QMP's
//! `set_password`, so changing the password does not need a restart.

use std::io;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// How long the QMP handshake may take before the node reports unavailable.
const QMP_TIMEOUT: Duration = Duration::from_secs(3);

/// The loopback ports one VM's VNC and QMP sockets use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VncPorts {
    /// The RFB port (`5900 + display`).
    pub vnc: u16,
    /// The VNC-over-WebSocket port.
    pub websocket: u16,
    /// The QMP control port.
    pub qmp: u16,
}

impl VncPorts {
    /// The QEMU display number (`-vnc host:<display>`).
    #[must_use]
    pub fn display(self) -> u16 {
        self.vnc - 5900
    }
}

/// FNV-1a over the instance name, so the same instance always gets the same
/// ports across restarts and provider calls.
fn hash(name: &str) -> u64 {
    let mut value: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        value ^= u64::from(*byte);
        value = value.wrapping_mul(0x0000_0100_0000_01b3);
    }
    value
}

/// The deterministic loopback ports for one VM.
///
/// VNC displays occupy 0..=399 (ports 5900..=6299), websocket ports
/// 10000..=10399, and QMP ports 10500..=10899, all bound to `127.0.0.1`.
#[must_use]
pub fn ports(instance: &str) -> VncPorts {
    let slot = (hash(instance) % 400) as u16;
    VncPorts {
        vnc: 5900 + slot,
        websocket: 10_000 + slot,
        qmp: 10_500 + slot,
    }
}

/// The QEMU keymap file name for a panel keymap value.
#[must_use]
pub fn qemu_keymap(keymap: &str) -> &str {
    match keymap {
        "de-de" => "de",
        other => other,
    }
}

/// The `raw.qemu` value that starts QEMU with a VNC websocket and a QMP
/// socket. The RFB display, the VNC websocket, and QMP all bind loopback only;
/// the node reaches them locally and the panel relays VNC through the tunnel.
#[must_use]
pub fn raw_qemu(keymap: &str, ports: VncPorts) -> String {
    format!(
        "-k {keymap} -qmp tcp:127.0.0.1:{qmp},server=on,wait=off -vnc 127.0.0.1:{display},password=on,websocket=127.0.0.1:{websocket}",
        keymap = qemu_keymap(keymap),
        qmp = ports.qmp,
        display = ports.display(),
        websocket = ports.websocket,
    )
}

/// A fresh VNC password: eight alphanumeric characters, the length RFB
/// authentication uses.
#[must_use]
pub fn fresh_password() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_owned()
}

/// Set the VNC password on a live QEMU through its QMP socket.
///
/// # Errors
///
/// Returns an I/O error when QMP is unreachable, rejects the handshake, or
/// refuses the command.
pub async fn set_password(qmp_port: u16, password: &str) -> io::Result<()> {
    let exchange = async {
        let stream = TcpStream::connect(("127.0.0.1", qmp_port)).await?;
        let (reader, mut writer) = stream.into_split();
        let mut reader = BufReader::new(reader);
        let mut line = String::new();

        // Greeting.
        line.clear();
        reader.read_line(&mut line).await?;
        if !line.contains("QMP") {
            return Err(io::Error::other(format!(
                "the QMP greeting was unexpected: {}",
                line.trim()
            )));
        }

        writer
            .write_all(b"{\"execute\":\"qmp_capabilities\"}\n")
            .await?;
        writer.flush().await?;
        line.clear();
        reader.read_line(&mut line).await?;
        if !line.contains("\"return\"") {
            return Err(io::Error::other(format!(
                "QMP refused capabilities: {}",
                line.trim()
            )));
        }

        let command = serde_json::json!({
            "execute": "set_password",
            "arguments": { "protocol": "vnc", "password": password },
        });
        writer.write_all(format!("{command}\n").as_bytes()).await?;
        writer.flush().await?;
        line.clear();
        reader.read_line(&mut line).await?;
        if line.contains("\"return\"") {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "QMP refused set_password: {}",
                line.trim()
            )))
        }
    };

    tokio::time::timeout(QMP_TIMEOUT, exchange)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the QMP handshake timed out"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_deterministic_and_distinct() {
        let first = ports("leaf-one");
        let again = ports("leaf-one");
        let other = ports("leaf-two");

        assert_eq!(first, again);
        assert_ne!(first.vnc, first.websocket);
        assert_ne!(first.websocket, first.qmp);
        assert!((5900..6300).contains(&first.vnc));
        assert!((10_000..10_400).contains(&first.websocket));
        assert!((10_500..10_900).contains(&first.qmp));
        assert_ne!(first, other);
    }

    #[test]
    fn raw_qemu_keeps_rfb_qmp_and_the_websocket_on_loopback() {
        let ports = VncPorts {
            vnc: 5910,
            websocket: 10_010,
            qmp: 10_510,
        };
        let raw = raw_qemu("de-de", ports);

        assert!(raw.contains("-k de "), "{raw}");
        assert!(raw.contains("-vnc 127.0.0.1:10,password=on"), "{raw}");
        assert!(raw.contains("websocket=127.0.0.1:10010"), "{raw}");
        assert!(raw.contains("-qmp tcp:127.0.0.1:10510"), "{raw}");
        assert!(!raw.contains("0.0.0.0"), "{raw}");
    }
    #[test]
    fn a_fresh_password_is_eight_alphanumeric_characters() {
        let password = fresh_password();
        assert_eq!(password.len(), 8);
        assert!(password.chars().all(|c| c.is_ascii_alphanumeric()));
    }
}
