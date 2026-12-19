//! Panel log storage on the local filesystem and the HTTP support uploader.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use domain_ops::{LogFileName, LogLevelCounts, PanelLogFile, PanelLogStore, PanelLogUploader};
use leaf_kernel::error::DomainError;
use serde::Deserialize;
use tokio::io::AsyncBufReadExt;

/// Reads the panel's log files from a directory on disk.
///
/// Only regular `.log` files directly inside the directory are listed; hidden
/// files, other extensions, directories, and symlinks are ignored.
pub struct FilePanelLogStore {
    directory: PathBuf,
}

impl FilePanelLogStore {
    /// Read logs from `directory`.
    #[must_use]
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    fn path(&self, name: &LogFileName) -> PathBuf {
        self.directory.join(name.as_str())
    }
}

fn unavailable(error: &std::io::Error) -> DomainError {
    tracing::warn!(%error, "panel log file access failed");
    DomainError::unavailable("panel log files")
}

async fn count_file_levels(path: &Path) -> Result<LogLevelCounts, DomainError> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|error| unavailable(&error))?;
    let mut lines = tokio::io::BufReader::new(file).lines();
    let mut counts = LogLevelCounts::default();
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|error| unavailable(&error))?
    {
        counts.observe(&line);
    }
    Ok(counts)
}

#[async_trait]
impl PanelLogStore for FilePanelLogStore {
    async fn list(&self) -> Result<Vec<PanelLogFile>, DomainError> {
        let mut entries = Vec::new();
        let mut directory = match tokio::fs::read_dir(&self.directory).await {
            Ok(directory) => directory,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(entries),
            Err(error) => return Err(unavailable(&error)),
        };
        while let Some(entry) = directory
            .next_entry()
            .await
            .map_err(|error| unavailable(&error))?
        {
            let file_name = entry.file_name();
            let Some(text) = file_name.to_str() else {
                continue;
            };
            let Ok(name) = LogFileName::parse(text) else {
                continue;
            };
            let file_type = match entry.file_type().await {
                Ok(file_type) => file_type,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(unavailable(&error)),
            };
            if !file_type.is_file() {
                continue;
            }
            let metadata = match entry.metadata().await {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(unavailable(&error)),
            };
            let counts = count_file_levels(&entry.path()).await?;
            entries.push(PanelLogFile::new(name, metadata.len(), counts));
        }
        entries.sort_by(|left, right| left.name().as_str().cmp(right.name().as_str()));
        Ok(entries)
    }

    async fn tail(&self, name: &LogFileName, lines: usize) -> Result<Vec<String>, DomainError> {
        let bytes = self.read(name).await?;
        let text = String::from_utf8_lossy(&bytes);
        let all: Vec<String> = text.lines().map(ToOwned::to_owned).collect();
        let start = all.len().saturating_sub(lines);
        Ok(all[start..].to_vec())
    }

    async fn read(&self, name: &LogFileName) -> Result<Vec<u8>, DomainError> {
        match tokio::fs::read(self.path(name)).await {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err(DomainError::not_found("log file"))
            }
            Err(error) => Err(unavailable(&error)),
        }
    }

    async fn delete(&self, names: &[LogFileName]) -> Result<u32, DomainError> {
        let mut deleted = 0u32;
        for name in names {
            match tokio::fs::remove_file(self.path(name)).await {
                Ok(()) => deleted = deleted.saturating_add(1),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(unavailable(&error)),
            }
        }
        Ok(deleted)
    }
}

/// Uploads panel logs to a configured support endpoint.
///
/// The upload is a `POST` with the log bytes as `text/plain`, the file name in
/// the `x-log-file` header, and a JSON response body carrying `url`.
pub struct HttpLogUploader {
    client: reqwest::Client,
    endpoint: Option<String>,
}

impl HttpLogUploader {
    /// Upload to `endpoint`, or report the support endpoint unavailable when
    /// it is `None` or blank.
    #[must_use]
    pub fn new(endpoint: Option<String>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client, endpoint }
    }
}

#[derive(Deserialize)]
struct UploadResponse {
    url: String,
}

#[async_trait]
impl PanelLogUploader for HttpLogUploader {
    async fn upload(&self, name: &LogFileName, contents: &[u8]) -> Result<String, DomainError> {
        let Some(endpoint) = self
            .endpoint
            .as_deref()
            .map(str::trim)
            .filter(|endpoint| !endpoint.is_empty())
        else {
            return Err(DomainError::unavailable("the support endpoint"));
        };
        let response = self
            .client
            .post(endpoint)
            .header("x-log-file", name.as_str())
            .header(reqwest::header::CONTENT_TYPE, "text/plain")
            .body(contents.to_vec())
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(%error, "panel log upload could not reach the support endpoint");
                DomainError::unavailable("the support endpoint")
            })?;
        if !response.status().is_success() {
            tracing::warn!(status = %response.status(), "panel log upload was refused");
            return Err(DomainError::unavailable("the support endpoint"));
        }
        let body: UploadResponse = response.json().await.map_err(|error| {
            tracing::warn!(%error, "panel log upload response was unreadable");
            DomainError::unavailable("the support endpoint")
        })?;
        let url = body.url.trim().to_owned();
        if url.is_empty() {
            return Err(DomainError::unavailable("the support endpoint"));
        }
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "leaf-panel-logs-{label}-{}-{sequence}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("a temporary directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn the_file_store_lists_tails_downloads_and_deletes_logs() {
        let directory = TempDirectory::new("store");
        let panel =
            "2026-12-18T10:00:00Z  INFO leaf: started\n2026-12-18T10:00:01Z ERROR leaf: failed\n";
        std::fs::write(directory.path().join("panel.log"), panel).expect("writes panel.log");
        std::fs::write(directory.path().join("worker.log"), "one line\n")
            .expect("writes worker.log");
        std::fs::write(directory.path().join("notes.txt"), "ignored").expect("writes notes.txt");
        std::fs::write(directory.path().join(".hidden.log"), "ignored").expect("writes hidden");
        let store = FilePanelLogStore::new(directory.path());

        let files = store.list().await.expect("lists");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name().as_str(), "panel.log");
        assert_eq!(
            files[0].size_bytes(),
            u64::try_from(panel.len()).expect("size fits")
        );
        assert_eq!(files[0].level_counts().info, 1);
        assert_eq!(files[0].level_counts().error, 1);
        assert_eq!(files[1].name().as_str(), "worker.log");

        let name = LogFileName::parse("panel.log").expect("valid name");
        let tail = store.tail(&name, 1).await.expect("tails");
        assert_eq!(tail.len(), 1);
        assert!(tail[0].ends_with("failed"), "{tail:?}");
        assert_eq!(store.read(&name).await.expect("reads"), panel.as_bytes());

        let deleted = store
            .delete(&[
                name.clone(),
                LogFileName::parse("missing.log").expect("valid"),
            ])
            .await
            .expect("deletes");
        assert_eq!(deleted, 1);
        assert_eq!(store.list().await.expect("lists").len(), 1);
        let missing = store.read(&name).await.expect_err("deleted file");
        assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
    }

    async fn serve_once(
        status: &'static str,
        body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
        let address = listener.local_addr().expect("an address");
        let handle = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accepts");
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            let mut content_length = None;
            let mut header_end = None;
            loop {
                if let Some(end) = header_end
                    && request.len() >= end + content_length.unwrap_or(0)
                {
                    break;
                }
                let read = stream.read(&mut buffer).await.expect("reads");
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                if header_end.is_none()
                    && let Some(position) =
                        request.windows(4).position(|bytes| bytes == b"\r\n\r\n")
                {
                    let end = position + 4;
                    header_end = Some(end);
                    let headers = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                    content_length = headers.lines().find_map(|line| {
                        line.strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                    });
                }
            }
            let response = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("writes the response");
            stream.flush().await.expect("flushes");
            String::from_utf8_lossy(&request).into_owned()
        });
        (format!("http://{address}/upload"), handle)
    }

    #[tokio::test]
    async fn the_http_uploader_posts_the_log_and_returns_the_link() {
        let (url, server) =
            serve_once("200 OK", r#"{"url":"https://support.example/logs/42"}"#).await;
        let uploader = HttpLogUploader::new(Some(url));
        let name = LogFileName::parse("panel.log").expect("valid name");
        let contents = "2026-12-18T10:00:00Z  INFO leaf: started\n";

        let link = uploader
            .upload(&name, contents.as_bytes())
            .await
            .expect("uploads");

        assert_eq!(link, "https://support.example/logs/42");
        let request = server.await.expect("the server task");
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("x-log-file: panel.log"), "{request}");
        assert!(request.ends_with(contents), "{request}");
    }

    #[tokio::test]
    async fn the_http_uploader_reports_unconfigured_unreachable_and_refused_endpoints() {
        let name = LogFileName::parse("panel.log").expect("valid name");

        let unconfigured = HttpLogUploader::new(None)
            .upload(&name, b"line\n")
            .await
            .expect_err("no endpoint");
        assert!(
            matches!(unconfigured, DomainError::Unavailable(_)),
            "{unconfigured}"
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
        let address = listener.local_addr().expect("an address");
        drop(listener);
        let unreachable = HttpLogUploader::new(Some(format!("http://{address}/upload")))
            .upload(&name, b"line\n")
            .await
            .expect_err("unreachable endpoint");
        assert!(
            matches!(unreachable, DomainError::Unavailable(_)),
            "{unreachable}"
        );

        let (url, server) = serve_once("500 Internal Server Error", "{}").await;
        let refused = HttpLogUploader::new(Some(url))
            .upload(&name, b"line\n")
            .await
            .expect_err("refused endpoint");
        assert!(matches!(refused, DomainError::Unavailable(_)), "{refused}");
        let _ = server.await;
    }
}
