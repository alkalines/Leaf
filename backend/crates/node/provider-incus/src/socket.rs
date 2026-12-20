//! The real transport: Incus over its unix socket.
//!
//! `incus-client` resolves the socket and hands back a `reqwest::Client` bound to
//! it; the requests are built here because the generated bindings for instance
//! creation drop the body, and a create without its configuration is not a
//! create. Everything the crate does provide (the socket, the base path) is used
//! as-is, so the client stays encapsulated in this module.

use std::collections::BTreeMap;

use async_trait::async_trait;
use incus_client::apis::configuration::Configuration;
use incus_client::unix_socket::unix_socket_configuration;
use serde_json::{Value, json};

use crate::api::{
    IncusCreateRequest, IncusError, IncusFileResponse, IncusInstance, IncusOperation,
    IncusTransport, parse_size_mb, status_of,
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

/// The image the instance starts from, as Incus resolves it.
///
/// A bare alias is a local one; `remote:alias` names the remote the node has to
/// fetch from, and the API wants that remote spelled out rather than its name.
fn image_source(image: &str) -> Value {
    let Some((remote, alias)) = image.split_once(':') else {
        return json!({ "type": "image", "alias": image });
    };

    match remote {
        "images" => json!({
            "type": "image",
            "alias": alias,
            "protocol": "simplestreams",
            "server": "https://images.linuxcontainers.org",
        }),
        "ubuntu" => json!({
            "type": "image",
            "alias": alias,
            "protocol": "simplestreams",
            "server": "https://cloud-images.ubuntu.com/releases",
        }),
        // An unknown remote is left to Incus, which reports it by name.
        _ => json!({ "type": "image", "alias": alias, "server": remote }),
    }
}

#[async_trait]
impl IncusTransport for UnixSocketTransport {
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        // Incus takes the instance as a source plus the settings it should have
        // once it exists; both are part of the same POST.
        let mut config = json!({
            "limits.cpu": request.cores.to_string(),
            "limits.memory": format!("{}MiB", request.memory_mb),
        });
        // A VM's VNC console is QEMU's own VNC websocket bound to loopback;
        // Incus' VGA console is SPICE, which noVNC does not speak.
        if request.kind == "virtual-machine"
            && let Some(object) = config.as_object_mut()
        {
            let ports = crate::vnc::ports(&request.name);
            object.insert(
                "raw.qemu".to_owned(),
                json!(crate::vnc::raw_qemu("en-us", ports)),
            );
        }
        let body = json!({
            "name": request.name,
            "type": request.kind,
            "source": image_source(&request.image),
            "config": config,
            "devices": {
                "root": {
                    "type": "disk",
                    "path": "/",
                    "pool": "leaf",
                    "size": format!("{}GiB", request.disk_gb),
                },
            },
        });

        let response = self
            .send(reqwest::Method::POST, "/instances", Some(body))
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
}
