//! The real transport: Incus over its unix socket.
//!
//! `incus-client` resolves the socket and hands back a `reqwest::Client` bound to
//! it; the requests are built here because the generated bindings for instance
//! creation drop the body, and a create without its configuration is not a
//! create. Everything the crate does provide (the socket, the base path) is used
//! as-is, so the client stays encapsulated in this module.

use std::collections::BTreeMap;

use async_trait::async_trait;
use futures::{SinkExt, StreamExt, stream};
use incus_client::apis::configuration::Configuration;
use incus_client::unix_socket::{resolve_socket_path, unix_socket_configuration};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use crate::api::{
    IncusCreateRequest, IncusError, IncusFileResponse, IncusInstance, IncusOperation,
    IncusTransport, IncusWebSocket, image_source, parse_size_mb, status_of,
};

/// Incus' API version prefix.
const API: &str = "/1.0";

/// The transport that talks to the daemon on this host.
pub struct UnixSocketTransport {
    configuration: Configuration,
}

impl UnixSocketTransport {
    /// Connect through the socket the environment names, or the default.
    ///
    /// # Errors
    ///
    /// Returns [`IncusError::Transport`] when the socket client cannot be built.
    pub fn connect() -> Result<Self, IncusError> {
        let configuration = unix_socket_configuration().map_err(|error| {
            IncusError::Transport(format!("cannot reach the incus socket: {error}"))
        })?;

        Ok(Self { configuration })
    }

    /// Build one request and read its body, mapping an error status.
    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, IncusError> {
        let url = format!("{}{API}{path}", self.configuration.base_path);
        let mut request = self.configuration.client.request(method, &url);

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request
            .send()
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))?;
        let status = response.status();

        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();

            return Err(IncusError::Refused {
                status: status.as_u16(),
                detail,
            });
        }

        response
            .json::<Value>()
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))
    }

    /// Build one request and read its body as text.
    async fn send_text(&self, method: reqwest::Method, path: &str) -> Result<String, IncusError> {
        let url = format!("{}{API}{path}", self.configuration.base_path);
        let response = self
            .configuration
            .client
            .request(method, &url)
            .send()
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))?;
        let status = response.status();

        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();

            return Err(IncusError::Refused {
                status: status.as_u16(),
                detail,
            });
        }

        response
            .text()
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))
    }
}

/// Read the operation id out of a response, which Incus writes as a URL.
fn operation_of(response: &Value) -> Result<IncusOperation, IncusError> {
    let url = response
        .get("operation")
        .and_then(Value::as_str)
        .ok_or_else(|| IncusError::Transport("the answer carries no operation".to_owned()))?;

    let id = url
        .rsplit('/')
        .next()
        .ok_or_else(|| IncusError::Transport(format!("the operation url {url} has no id")))?;

    Ok(IncusOperation { id: id.to_owned() })
}

/// The JSON body Incus receives when creating an instance.
fn create_body(request: &IncusCreateRequest) -> Value {
    // Incus takes the instance as a source plus the settings it should have
    // once it exists; both are part of the same POST.
    let mut config = json!({
        "limits.cpu": request.cores.to_string(),
        "limits.memory": format!("{}MiB", request.memory_mb),
    });
    // A VM's VNC console is QEMU's own VNC websocket bound to loopback;
    // Incus' VGA console is SPICE, which noVNC does not speak. Most images
    // are not signed for UEFI Secure Boot, so Incus refuses to start them
    // unless secure boot is disabled explicitly.
    if request.kind == "virtual-machine"
        && let Some(object) = config.as_object_mut()
    {
        let ports = crate::vnc::ports(&request.name);
        object.insert(
            "raw.qemu".to_owned(),
            json!(crate::vnc::raw_qemu("en-us", ports)),
        );
        object.insert("security.secureboot".to_owned(), json!("false"));
    }

    let mut devices = json!({
        "root": {
            "type": "disk",
            "path": "/",
            "pool": request.pool,
            "size": format!("{}GiB", request.disk_gb),
        },
    });
    if let Some(network) = &request.network
        && let Some(object) = devices.as_object_mut()
    {
        object.insert(
            "eth0".to_owned(),
            json!({ "type": "nic", "name": "eth0", "network": network }),
        );
    }

    json!({
        "name": request.name,
        "type": request.kind,
        "source": image_source(&request.image),
        "config": config,
        "devices": devices,
    })
}
#[async_trait]
impl IncusTransport for UnixSocketTransport {
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        let response = self
            .send(
                reqwest::Method::POST,
                "/instances",
                Some(create_body(request)),
            )
            .await?;

        operation_of(&response)
    }

    async fn wait(&self, operation: &str) -> Result<(), IncusError> {
        // A wait answers when the operation ends; a failed operation reports its
        // error status in the body, which is what a caller needs to see.
        let response = self
            .send(
                reqwest::Method::GET,
                &format!("/operations/{operation}/wait"),
                None,
            )
            .await?;

        let status = response
            .get("metadata")
            .and_then(|metadata| metadata.get("status"))
            .and_then(Value::as_str)
            .unwrap_or_default();

        if status == "Success" {
            return Ok(());
        }

        // Incus puts the reason in the operation's own error field; a failure
        // without it is reported with the status alone.
        let reason = response
            .get("metadata")
            .and_then(|metadata| metadata.get("err"))
            .and_then(Value::as_str)
            .filter(|reason| !reason.is_empty())
            .unwrap_or(status);

        Err(IncusError::Refused {
            status: 500,
            detail: format!("the operation ended as {status}: {reason}"),
        })
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        let response = self
            .send(reqwest::Method::GET, &format!("/instances/{name}"), None)
            .await?;
        let metadata = response
            .get("metadata")
            .ok_or_else(|| IncusError::Transport("the answer carries no instance".to_owned()))?;
        let status = metadata
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let memory_limit_mb = metadata
            .get("config")
            .and_then(|config| config.get("limits.memory"))
            .and_then(Value::as_str)
            .or_else(|| {
                metadata
                    .get("expanded_config")
                    .and_then(|config| config.get("limits.memory"))
                    .and_then(Value::as_str)
            })
            .map_or(0, parse_size_mb);

        Ok(IncusInstance {
            name: name.to_owned(),
            status: status_of(status),
            memory_limit_mb,
        })
    }

    async fn set_state(&self, name: &str, action: &str) -> Result<IncusOperation, IncusError> {
        let body = json!({ "action": action });
        let response = self
            .send(
                reqwest::Method::PUT,
                &format!("/instances/{name}/state"),
                Some(body),
            )
            .await?;

        operation_of(&response)
    }

    async fn delete(&self, name: &str) -> Result<IncusOperation, IncusError> {
        let response = self
            .send(reqwest::Method::DELETE, &format!("/instances/{name}"), None)
            .await?;

        operation_of(&response)
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, IncusError> {
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|error| IncusError::Transport(format!("bad method {method}: {error}")))?;
        self.send(method, path, body).await
    }

    async fn request_text(&self, method: &str, path: &str) -> Result<String, IncusError> {
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|error| IncusError::Transport(format!("bad method {method}: {error}")))?;
        self.send_text(method, path).await
    }

    async fn file_request(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
    ) -> Result<IncusFileResponse, IncusError> {
        let method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|error| IncusError::Transport(format!("bad method {method}: {error}")))?;
        let url = format!("{}{API}{path}", self.configuration.base_path);
        let mut request = self.configuration.client.request(method, &url);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        let response = request
            .send()
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))?;
        let status = response.status();

        if !status.is_success() {
            let detail = response.text().await.unwrap_or_default();

            return Err(IncusError::Refused {
                status: status.as_u16(),
                detail,
            });
        }

        let headers: BTreeMap<String, String> = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                value
                    .to_str()
                    .ok()
                    .map(|value| (name.as_str().to_owned(), value.to_owned()))
            })
            .collect();
        let body = response
            .bytes()
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))?
            .to_vec();

        Ok(IncusFileResponse { headers, body })
    }

    async fn websocket(&self, path: &str) -> Result<IncusWebSocket, IncusError> {
        let (socket_path, _) = resolve_socket_path(None);
        let stream = tokio::net::UnixStream::connect(&socket_path)
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))?;
        let url = format!("ws://localhost{API}{path}");
        let (websocket, _) = tokio_tungstenite::client_async(url, stream)
            .await
            .map_err(|error| IncusError::Transport(error.to_string()))?;
        let (mut sink, mut source) = websocket.split();
        let (input_tx, mut input_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(32);
        let (output_tx, output_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(32);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    incoming = source.next() => {
                        match incoming {
                            Some(Ok(Message::Binary(bytes))) => {
                                if output_tx.send(bytes.to_vec()).await.is_err() {
                                    break;
                                }
                            }
                            Some(Ok(Message::Text(text))) => {
                                if output_tx.send(text.as_bytes().to_vec()).await.is_err() {
                                    break;
                                }
                            }
                            Some(Ok(Message::Ping(payload))) => {
                                if sink.send(Message::Pong(payload)).await.is_err() {
                                    break;
                                }
                            }
                            Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                            Some(Ok(_)) => {}
                        }
                    }
                    outgoing = input_rx.recv() => {
                        match outgoing {
                            Some(bytes) => {
                                if sink.send(Message::Binary(bytes.into())).await.is_err() {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                }
            }
        });

        Ok(IncusWebSocket {
            input: input_tx,
            output: Box::pin(stream::unfold(output_rx, |mut receiver| async move {
                receiver.recv().await.map(|bytes| (bytes, receiver))
            })),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{IncusStatus, status_of};

    #[test]
    fn an_operation_url_yields_its_id() {
        let response = json!({ "operation": "/1.0/operations/8f3a2b" });

        assert_eq!(
            operation_of(&response).expect("an id").id,
            "8f3a2b".to_owned()
        );
    }

    #[test]
    fn incus_status_words_map_to_the_apis() {
        assert_eq!(status_of("Running"), IncusStatus::Running);
        assert_eq!(status_of("Stopped"), IncusStatus::Stopped);
        assert_eq!(status_of("Error"), IncusStatus::Error);
        assert_eq!(status_of("Deleting"), IncusStatus::Deleting);
    }

    #[test]
    fn a_virtual_machine_disables_secureboot() {
        let body = create_body(&IncusCreateRequest {
            name: "leaf-vm".to_owned(),
            kind: "virtual-machine".to_owned(),
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 512,
            disk_gb: 10,
            network: None,
            pool: "leaf".to_owned(),
        });

        assert_eq!(body["config"]["security.secureboot"], "false");
    }

    #[test]
    fn a_container_does_not_set_secureboot() {
        let body = create_body(&IncusCreateRequest {
            name: "leaf-container".to_owned(),
            kind: "container".to_owned(),
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 512,
            disk_gb: 10,
            network: None,
            pool: "leaf".to_owned(),
        });

        assert!(body["config"].get("security.secureboot").is_none());
    }

    #[test]
    fn a_network_attaches_eth0_to_the_instance() {
        let body = create_body(&IncusCreateRequest {
            name: "leaf-container".to_owned(),
            kind: "container".to_owned(),
            image: "images:alpine/3.22".to_owned(),
            cores: 1,
            memory_mb: 512,
            disk_gb: 10,
            network: Some("leaf-abc".to_owned()),
            pool: "leaf".to_owned(),
        });

        assert_eq!(body["devices"]["eth0"]["network"], "leaf-abc");
        assert_eq!(body["devices"]["eth0"]["type"], "nic");
    }
}
