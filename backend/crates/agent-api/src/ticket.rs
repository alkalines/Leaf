//! Data-port ticket payloads: the panel asks the node for a short-lived ticket
//! scoped to one instance and one action, and answers the browser the node's
//! data URL with it.

use serde::{Deserialize, Serialize};

/// What a ticket authorizes on the node's data port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataPortAction {
    /// A text console session.
    Console,
    /// A VNC session.
    Vnc,
    /// A file download.
    Download,
    /// A file upload.
    Upload,
}

impl DataPortAction {
    /// The wire name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Vnc => "vnc",
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }
}

/// Request a console ticket for one instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleTicketRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// Whether the ticket opens a VNC session instead of a text console.
    #[serde(default)]
    pub vnc: bool,
}

/// Which file transfer a file ticket authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileTicketAction {
    /// Download one file.
    Download,
    /// Upload one file.
    Upload,
}

/// Request a file ticket for one instance and one path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTicketRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The transfer direction.
    pub action: FileTicketAction,
    /// The path inside the instance root the ticket is scoped to.
    pub path: String,
}

/// The node's data URL and the ticket that opens one action on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataPortTicket {
    /// The browser-reachable data URL for the action.
    pub url: String,
    /// The single-use ticket.
    pub ticket: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_console_ticket_request_round_trips() {
        let request = ConsoleTicketRequest {
            provider_id: "leaf-1".to_owned(),
            vnc: true,
        };
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert_eq!(encoded, json!({ "provider_id": "leaf-1", "vnc": true }));
        let decoded: ConsoleTicketRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, request);
    }

    #[test]
    fn a_file_ticket_request_names_its_action_and_path() {
        let request = FileTicketRequest {
            provider_id: "leaf-1".to_owned(),
            action: FileTicketAction::Upload,
            path: "/server.properties".to_owned(),
        };
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert_eq!(encoded["action"], "upload");
        assert_eq!(encoded["path"], "/server.properties");
        let decoded: FileTicketRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, request);
    }

    #[test]
    fn a_data_port_ticket_round_trips() {
        let ticket = DataPortTicket {
            url: "https://node1.example.com/console/leaf-1".to_owned(),
            ticket: "signed".to_owned(),
            expires_at_unix_ms: 1_700_000_060_000,
        };
        let decoded: DataPortTicket =
            serde_json::from_value(serde_json::to_value(&ticket).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, ticket);
    }

    #[test]
    fn data_port_actions_use_snake_case_names() {
        for (action, name) in [
            (DataPortAction::Console, "console"),
            (DataPortAction::Vnc, "vnc"),
            (DataPortAction::Download, "download"),
            (DataPortAction::Upload, "upload"),
        ] {
            assert_eq!(action.as_str(), name);
            assert_eq!(serde_json::to_value(action).expect("encoded"), json!(name));
        }
    }
}
