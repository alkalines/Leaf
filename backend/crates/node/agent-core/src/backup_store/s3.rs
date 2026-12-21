//! S3-compatible backup store reached only through object-scoped presigned
//! URLs issued by the panel.
//!
//! The node holds no long-lived S3 access key, secret, or session token. The
//! panel signs one URL per object and operation (`presigned_get_url`,
//! `presigned_put_url`, `presigned_delete_url`) with a short expiry; the node
//! verifies the URL is bound to the requested object, is not expired, and
//! sends it without signing anything itself.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use url::Url;

use super::{BackupStoreAdapter, parse_location};
use crate::backups::BackupStore;

/// The configuration key naming the S3-compatible endpoint.
pub const S3_ENDPOINT: &str = "endpoint";
/// The configuration key naming the bucket.
pub const S3_BUCKET: &str = "bucket";
/// The configuration key holding the object-scoped download URL.
pub const S3_PRESIGNED_GET_URL: &str = "presigned_get_url";
/// The configuration key holding the object-scoped upload URL.
pub const S3_PRESIGNED_PUT_URL: &str = "presigned_put_url";
/// The configuration key holding the object-scoped delete URL.
pub const S3_PRESIGNED_DELETE_URL: &str = "presigned_delete_url";

/// Long-lived credential keys the node refuses in a store descriptor.
const FORBIDDEN_CREDENTIAL_KEYS: &[&str] = &["access_key", "secret_key", "session_token"];

/// One HTTP request the S3 adapter sends through a presigned URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Request {
    /// The HTTP method.
    pub method: String,
    /// The absolute request URL.
    pub url: String,
    /// Lowercase header names and their values.
    pub headers: BTreeMap<String, String>,
    /// The request body.
    pub body: Vec<u8>,
}

/// The status and body S3 answers with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Response {
    /// The HTTP status.
    pub status: u16,
    /// The response body.
    pub body: Vec<u8>,
}

/// The HTTP transport the S3 adapter sends presigned requests through.
#[async_trait]
pub trait S3Transport: Send + Sync {
    /// Send one request, returning the response or a transport reason.
    async fn send(&self, request: S3Request) -> Result<S3Response, String>;
}

/// The production transport backed by `reqwest`.
pub struct ReqwestS3Transport {
    client: reqwest::Client,
}

impl ReqwestS3Transport {
    /// Build a transport with a default HTTP client.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the client cannot be built.
    pub fn new() -> Result<Self, DomainError> {
        let client = reqwest::Client::builder()
            .build()
            .map_err(|error| DomainError::unavailable(format!("backup store: {error}")))?;
        Ok(Self { client })
    }
}

#[async_trait]
impl S3Transport for ReqwestS3Transport {
    async fn send(&self, request: S3Request) -> Result<S3Response, String> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut builder = self.client.request(method, &request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if !request.body.is_empty() {
            builder = builder.body(request.body);
        }
        let response = builder.send().await.map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|error| error.to_string())?
            .to_vec();
        Ok(S3Response { status, body })
    }
}

/// Archives kept in an S3-compatible bucket, reached only through presigned
/// object URLs the panel issues.
#[derive(Clone)]
pub struct S3BackupStore {
    scheme: String,
    host: String,
    base_path: String,
    bucket: String,
    presigned: BTreeMap<String, String>,
    transport: Arc<dyn S3Transport>,
}

impl S3BackupStore {
    /// Build the adapter from a store descriptor's configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required entry is missing,
    /// malformed, or carries a long-lived credential, or
    /// [`DomainError::Unavailable`] when the HTTP client cannot be built.
    pub fn from_store(store: &BackupStore) -> Result<Self, DomainError> {
        let transport: Arc<dyn S3Transport> = Arc::new(ReqwestS3Transport::new()?);
        Self::with_transport(store, transport)
    }

    /// Build the adapter over an explicit transport, for tests.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required entry is missing,
    /// malformed, or carries a long-lived credential.
    pub fn with_transport(
        store: &BackupStore,
        transport: Arc<dyn S3Transport>,
    ) -> Result<Self, DomainError> {
        let configuration = store.configuration();
        for key in FORBIDDEN_CREDENTIAL_KEYS {
            if configuration
                .get(*key)
                .is_some_and(|value| !value.trim().is_empty())
            {
                return Err(DomainError::validation(
                    key,
                    "the node holds no long-lived S3 credentials; the panel issues presigned URLs",
                ));
            }
        }
        let endpoint = required(configuration, S3_ENDPOINT)?;
        let (scheme, host, base_path) = parse_endpoint(endpoint)?;
        let bucket = required(configuration, S3_BUCKET)?;
        if bucket.contains('/') || bucket.chars().any(char::is_whitespace) {
            return Err(DomainError::validation(
                S3_BUCKET,
                "must not contain slashes or whitespace",
            ));
        }
        let mut presigned = BTreeMap::new();
        for key in [
            S3_PRESIGNED_GET_URL,
            S3_PRESIGNED_PUT_URL,
            S3_PRESIGNED_DELETE_URL,
        ] {
            if let Some(url) = configuration.get(key)
                && !url.trim().is_empty()
            {
                presigned.insert(key.to_owned(), url.trim().to_owned());
            }
        }
        Ok(Self {
            scheme,
            host,
            base_path,
            bucket: bucket.to_owned(),
            presigned,
            transport,
        })
    }

    fn object_path(&self, location: &str) -> String {
        format!(
            "{}/{}/{}",
            self.base_path,
            uri_encode(&self.bucket, true),
            uri_encode(location, false)
        )
    }

    fn presigned_request(
        &self,
        key: &'static str,
        method: &str,
        location: &str,
        body: Vec<u8>,
    ) -> Result<S3Request, DomainError> {
        let raw = self.presigned.get(key).ok_or_else(|| {
            DomainError::validation(key, "the panel has not issued a presigned URL")
        })?;
        let url =
            Url::parse(raw).map_err(|_| DomainError::validation(key, "must be an absolute URL"))?;
        if url.scheme() != self.scheme || url.host_str().is_none() || !self.host_matches(&url) {
            return Err(DomainError::validation(
                key,
                "must point at the configured S3 endpoint",
            ));
        }
        if url.path() != self.object_path(location) {
            return Err(DomainError::validation(
                key,
                "is bound to another object than the requested archive",
            ));
        }
        let expires_at = presigned_expiry(&url, key)?;
        if now_seconds() >= expires_at {
            return Err(DomainError::Forbidden);
        }
        Ok(S3Request {
            method: method.to_owned(),
            url: raw.clone(),
            headers: BTreeMap::new(),
            body,
        })
    }

    fn host_matches(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        match url.port() {
            Some(port) => format!("{host}:{port}") == self.host,
            None => host == self.host,
        }
    }

    async fn send(&self, request: S3Request) -> Result<S3Response, DomainError> {
        self.transport
            .send(request)
            .await
            .map_err(|reason| DomainError::unavailable(format!("backup store: {reason}")))
    }
}

#[async_trait]
impl BackupStoreAdapter for S3BackupStore {
    async fn put(&self, location: &str, bytes: &[u8]) -> Result<(), DomainError> {
        let location = parse_location(location)?;
        let request =
            self.presigned_request(S3_PRESIGNED_PUT_URL, "PUT", &location, bytes.to_vec())?;
        let response = self.send(request).await?;
        expect_success(&response, "write")
    }

    async fn get(&self, location: &str) -> Result<Vec<u8>, DomainError> {
        let location = parse_location(location)?;
        let request = self.presigned_request(S3_PRESIGNED_GET_URL, "GET", &location, Vec::new())?;
        let response = self.send(request).await?;
        expect_success(&response, "read")?;
        Ok(response.body)
    }

    async fn delete(&self, location: &str) -> Result<(), DomainError> {
        let location = parse_location(location)?;
        let request =
            self.presigned_request(S3_PRESIGNED_DELETE_URL, "DELETE", &location, Vec::new())?;
        let response = self.send(request).await?;
        expect_success(&response, "delete")
    }

    async fn list(&self, _prefix: &str) -> Result<Vec<String>, DomainError> {
        Err(DomainError::unsupported("s3 backup listing"))
    }
}

/// The expiry instant encoded in an S3 `SigV4` presigned URL.
fn presigned_expiry(url: &Url, key: &'static str) -> Result<u64, DomainError> {
    let query: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
    let date = query.get("X-Amz-Date").ok_or_else(|| {
        DomainError::validation(key, "a presigned URL needs an X-Amz-Date expiry")
    })?;
    let expires = query
        .get("X-Amz-Expires")
        .ok_or_else(|| {
            DomainError::validation(key, "a presigned URL needs an X-Amz-Expires bound")
        })?
        .parse::<u64>()
        .map_err(|_| DomainError::validation(key, "X-Amz-Expires must be seconds"))?;
    let issued = parse_amz_date(date)
        .ok_or_else(|| DomainError::validation(key, "X-Amz-Date must be an ISO 8601 UTC stamp"))?;
    issued
        .checked_add(expires)
        .ok_or_else(|| DomainError::validation(key, "the presigned URL expiry overflows"))
}

fn required<'a>(
    configuration: &'a BTreeMap<String, String>,
    key: &'static str,
) -> Result<&'a str, DomainError> {
    let value = configuration.get(key).map_or("", String::as_str);
    if value.trim().is_empty() {
        return Err(DomainError::validation(key, "must not be blank"));
    }
    Ok(value)
}

fn parse_endpoint(endpoint: &str) -> Result<(String, String, String), DomainError> {
    let parsed = Url::parse(endpoint)
        .map_err(|_| DomainError::validation(S3_ENDPOINT, "must be an http or https url"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(DomainError::validation(
            S3_ENDPOINT,
            "must be an http or https url without credentials, a query, or a fragment",
        ));
    }
    let Some(host_name) = parsed.host_str() else {
        return Err(DomainError::validation(
            S3_ENDPOINT,
            "must be an http or https url",
        ));
    };
    let host = match parsed.port() {
        Some(port) => format!("{host_name}:{port}"),
        None => host_name.to_owned(),
    };
    let base_path = parsed.path().trim_end_matches('/').to_owned();
    Ok((parsed.scheme().to_owned(), host, base_path))
}

fn expect_success(response: &S3Response, operation: &str) -> Result<(), DomainError> {
    match response.status {
        200..=299 => Ok(()),
        404 => Err(DomainError::not_found("backup archive")),
        401 | 403 => Err(DomainError::Forbidden),
        409 => Err(DomainError::conflict(format!(
            "backup store refused {operation}"
        ))),
        status => Err(DomainError::unavailable(format!(
            "backup store answered {status}"
        ))),
    }
}

fn uri_encode(input: &str, encode_slash: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved || (!encode_slash && *byte == b'/') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
/// Format Unix seconds as the `YYYYMMDDTHHMMSSZ` stamp `SigV4` URLs carry.
fn format_amz_date(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let time = seconds % 86_400;
    let hour = time / 3_600;
    let minute = (time % 3_600) / 60;
    let second = time % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

/// Parse the `YYYYMMDDTHHMMSSZ` stamp `SigV4` presigned URLs carry.
fn parse_amz_date(text: &str) -> Option<u64> {
    if text.len() != 16 || !text.ends_with('Z') {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: i64 = text.get(4..6)?.parse().ok()?;
    let day: i64 = text.get(6..8)?.parse().ok()?;
    if text.get(8..9)? != "T" {
        return None;
    }
    let hour: u64 = text.get(9..11)?.parse().ok()?;
    let minute: u64 = text.get(11..13)?.parse().ok()?;
    let second: u64 = text.get(13..15)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour >= 24
        || minute >= 60
        || second >= 60
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = u64::try_from(days).ok()?.checked_mul(86_400)?;
    seconds.checked_add(hour * 3_600 + minute * 60 + second)
}
#[cfg(test)]
fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use url::Url;

    use super::*;
    use crate::backups::STORE_S3;

    const TEST_BUCKET: &str = "test-bucket";

    fn configuration() -> BTreeMap<String, String> {
        let now = now_seconds();
        BTreeMap::from([
            (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
            (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
            (
                S3_PRESIGNED_GET_URL.to_owned(),
                presigned_url("backups/one.tar.gz", now - 60, 900),
            ),
            (
                S3_PRESIGNED_PUT_URL.to_owned(),
                presigned_url("backups/one.tar.gz", now - 60, 900),
            ),
            (
                S3_PRESIGNED_DELETE_URL.to_owned(),
                presigned_url("backups/one.tar.gz", now - 60, 900),
            ),
        ])
    }

    fn now_seconds() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs())
    }

    fn presigned_url(location: &str, issued_seconds: u64, expires: u64) -> String {
        let date = format_amz_date(issued_seconds);
        format!(
            "http://127.0.0.1:9000/{TEST_BUCKET}/{location}?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAEXAMPLE%2F{date}%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Date={date}&X-Amz-Expires={expires}&X-Amz-SignedHeaders=host&X-Amz-Signature=panel-signed"
        )
    }

    fn presigned_configuration(
        key: &str,
        location: &str,
        issued_seconds: u64,
        expires: u64,
    ) -> BTreeMap<String, String> {
        BTreeMap::from([
            (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
            (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
            (
                key.to_owned(),
                presigned_url(location, issued_seconds, expires),
            ),
        ])
    }

    #[derive(Default)]
    struct FakeS3 {
        objects: Mutex<BTreeMap<String, Vec<u8>>>,
        requests: Mutex<Vec<S3Request>>,
        fail_status: Mutex<Option<u16>>,
        transport_error: Mutex<Option<String>>,
    }

    impl FakeS3 {
        fn with_fail_status(status: u16) -> Self {
            let fake = Self::default();
            *fake.fail_status.lock().expect("no test panics") = Some(status);
            fake
        }

        fn with_transport_error(reason: &str) -> Self {
            let fake = Self::default();
            *fake.transport_error.lock().expect("no test panics") = Some(reason.to_owned());
            fake
        }

        fn requests(&self) -> Vec<S3Request> {
            self.requests.lock().expect("no test panics").clone()
        }

        fn put_object(&self, path: &str, body: Vec<u8>) -> S3Response {
            self.objects
                .lock()
                .expect("no test panics")
                .insert(object_key(path), body);
            S3Response {
                status: 200,
                body: Vec::new(),
            }
        }

        fn get_object(&self, path: &str) -> S3Response {
            match self
                .objects
                .lock()
                .expect("no test panics")
                .get(&object_key(path))
            {
                Some(body) => S3Response {
                    status: 200,
                    body: body.clone(),
                },
                None => S3Response {
                    status: 404,
                    body: Vec::new(),
                },
            }
        }

        fn delete_object(&self, path: &str) -> S3Response {
            let removed = self
                .objects
                .lock()
                .expect("no test panics")
                .remove(&object_key(path))
                .is_some();
            S3Response {
                status: if removed { 204 } else { 404 },
                body: Vec::new(),
            }
        }
    }

    fn object_key(path: &str) -> String {
        let bucket_prefix = format!("/{TEST_BUCKET}/");
        percent_decode(path.strip_prefix(&bucket_prefix).expect("a bucket path"))
    }

    #[async_trait]
    impl S3Transport for FakeS3 {
        async fn send(&self, request: S3Request) -> Result<S3Response, String> {
            self.requests
                .lock()
                .expect("no test panics")
                .push(request.clone());
            if let Some(error) = self.transport_error.lock().expect("no test panics").clone() {
                return Err(error);
            }
            if let Some(status) = *self.fail_status.lock().expect("no test panics") {
                return Ok(S3Response {
                    status,
                    body: Vec::new(),
                });
            }
            let url = Url::parse(&request.url).expect("a valid request url");
            let path = url.path().to_owned();
            Ok(match request.method.as_str() {
                "PUT" => self.put_object(&path, request.body),
                "GET" => self.get_object(&path),
                "DELETE" => self.delete_object(&path),
                _ => S3Response {
                    status: 400,
                    body: Vec::new(),
                },
            })
        }
    }

    fn percent_decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut decoded = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' && index + 2 < bytes.len() {
                let high = char::from(bytes[index + 1]).to_digit(16);
                let low = char::from(bytes[index + 2]).to_digit(16);
                if let (Some(high), Some(low)) = (high, low) {
                    decoded.push(u8::try_from(high * 16 + low).expect("a byte"));
                    index += 3;
                    continue;
                }
            }
            decoded.push(bytes[index]);
            index += 1;
        }
        String::from_utf8_lossy(&decoded).into_owned()
    }

    fn adapter(fake: Arc<FakeS3>) -> S3BackupStore {
        let store = BackupStore::new(STORE_S3, configuration(), "").expect("a store");
        let transport: Arc<dyn S3Transport> = fake;
        S3BackupStore::with_transport(&store, transport).expect("an adapter")
    }

    #[tokio::test]
    async fn presigned_urls_are_used_without_signing_and_expire() {
        let fake = Arc::new(FakeS3::default());
        fake.put_object(
            &format!("/{TEST_BUCKET}/backups/one.tar.gz"),
            b"archive".to_vec(),
        );
        let now = now_seconds();
        let configuration =
            presigned_configuration(S3_PRESIGNED_GET_URL, "backups/one.tar.gz", now - 60, 900);
        let store = BackupStore::new(STORE_S3, configuration, "").expect("a store");
        let transport: Arc<dyn S3Transport> = fake.clone();
        let adapter = S3BackupStore::with_transport(&store, transport).expect("an adapter");

        let bytes = adapter
            .get("backups/one.tar.gz")
            .await
            .expect("the presigned url reads the archive");
        assert_eq!(bytes, b"archive");
        let requests = fake.requests();
        let request = requests.first().expect("one request");
        assert_eq!(request.method, "GET");
        assert!(
            request.url.contains("X-Amz-Signature=panel-signed"),
            "{}",
            request.url
        );
        assert!(
            !request.headers.contains_key("authorization"),
            "the node never signs its own requests: {:?}",
            request.headers
        );
        assert!(!request.headers.contains_key("x-amz-security-token"));

        let expired_configuration =
            presigned_configuration(S3_PRESIGNED_GET_URL, "backups/one.tar.gz", now - 2_000, 900);
        let expired_store = BackupStore::new(STORE_S3, expired_configuration, "").expect("a store");
        let transport: Arc<dyn S3Transport> = fake.clone();
        let expired = S3BackupStore::with_transport(&expired_store, transport)
            .expect("an adapter for the expired url");
        let error = expired
            .get("backups/one.tar.gz")
            .await
            .expect_err("an expired presigned url is refused");
        assert!(matches!(error, DomainError::Forbidden), "{error}");

        let missing_configuration = BTreeMap::from([
            (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
            (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
        ]);
        let missing_store = BackupStore::new(STORE_S3, missing_configuration, "").expect("a store");
        let transport: Arc<dyn S3Transport> = fake;
        let missing = S3BackupStore::with_transport(&missing_store, transport)
            .expect("config without secrets is valid");
        let error = missing
            .get("backups/one.tar.gz")
            .await
            .expect_err("a missing presigned url is refused");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == S3_PRESIGNED_GET_URL),
            "{error}"
        );
    }

    #[test]
    fn long_lived_s3_credentials_are_refused_on_the_node() {
        let fake: Arc<dyn S3Transport> = Arc::new(FakeS3::default());
        for key in ["access_key", "secret_key", "session_token"] {
            let mut configuration = BTreeMap::from([
                (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
                (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
                (key.to_owned(), "secret".to_owned()),
            ]);
            if key != "access_key" {
                configuration.insert("access_key".to_owned(), "AKIAEXAMPLE".to_owned());
            }
            let store = BackupStore::new(STORE_S3, configuration, "").expect("a store");
            let error = S3BackupStore::with_transport(&store, fake.clone())
                .err()
                .expect("long-lived credentials are refused");
            assert!(
                matches!(error, DomainError::Validation { .. }),
                "{key}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn presigned_put_and_delete_are_scoped_to_the_object() {
        let fake = Arc::new(FakeS3::default());
        let now = now_seconds();
        let mut configuration =
            presigned_configuration(S3_PRESIGNED_PUT_URL, "backups/one.tar.gz", now - 60, 900);
        configuration.insert(
            S3_PRESIGNED_DELETE_URL.to_owned(),
            presigned_url("backups/one.tar.gz", now - 60, 900),
        );
        let store = BackupStore::new(STORE_S3, configuration, "").expect("a store");
        let transport: Arc<dyn S3Transport> = fake.clone();
        let adapter = S3BackupStore::with_transport(&store, transport).expect("an adapter");

        adapter
            .put("backups/one.tar.gz", b"new")
            .await
            .expect("the presigned put stores the archive");
        adapter
            .delete("backups/one.tar.gz")
            .await
            .expect("the presigned delete removes the archive");
        let error = adapter
            .put("backups/other.tar.gz", b"escape")
            .await
            .expect_err("the presigned url is bound to one object");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");

        let wrong = BTreeMap::from([
            (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
            (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
            (
                S3_PRESIGNED_GET_URL.to_owned(),
                presigned_url("backups/other.tar.gz", now - 60, 900),
            ),
        ]);
        let wrong_store = BackupStore::new(STORE_S3, wrong, "").expect("a store");
        let transport: Arc<dyn S3Transport> = fake;
        let wrong_adapter = S3BackupStore::with_transport(&wrong_store, transport)
            .expect("an adapter for a mismatched url");
        let error = wrong_adapter
            .get("backups/one.tar.gz")
            .await
            .expect_err("a url for another object is refused");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[tokio::test]
    async fn s3_listing_without_credentials_is_unsupported() {
        let configuration = BTreeMap::from([
            (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
            (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
        ]);
        let store = BackupStore::new(STORE_S3, configuration, "").expect("a store");
        let transport: Arc<dyn S3Transport> = Arc::new(FakeS3::default());
        let adapter = S3BackupStore::with_transport(&store, transport)
            .expect("config without secrets is valid");
        let error = adapter
            .list("backups/")
            .await
            .expect_err("the node cannot list without credentials");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    }

    #[tokio::test]
    async fn s3_failures_map_to_domain_errors() {
        let store = BackupStore::new(STORE_S3, configuration(), "").expect("a store");

        let forbidden: Arc<dyn S3Transport> = Arc::new(FakeS3::with_fail_status(403));
        let adapter = S3BackupStore::with_transport(&store, forbidden).expect("an adapter");
        let error = adapter
            .get("backups/one.tar.gz")
            .await
            .expect_err("a refused read");
        assert!(matches!(error, DomainError::Forbidden), "{error}");

        let broken: Arc<dyn S3Transport> = Arc::new(FakeS3::with_fail_status(500));
        let adapter = S3BackupStore::with_transport(&store, broken).expect("an adapter");
        let error = adapter
            .put("backups/one.tar.gz", b"bytes")
            .await
            .expect_err("a broken write");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error}");

        let unreachable: Arc<dyn S3Transport> =
            Arc::new(FakeS3::with_transport_error("connection refused"));
        let adapter = S3BackupStore::with_transport(&store, unreachable).expect("an adapter");
        let error = adapter
            .get("backups/one.tar.gz")
            .await
            .expect_err("an unreachable read");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error}");

        let adapter = self::adapter(Arc::new(FakeS3::default()));
        let error = adapter
            .delete("backups/one.tar.gz")
            .await
            .expect_err("a missing delete");
        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[test]
    fn s3_configuration_is_validated() {
        let fake: Arc<dyn S3Transport> = Arc::new(FakeS3::default());
        for key in [S3_ENDPOINT, S3_BUCKET] {
            let mut config = configuration();
            config.remove(key);
            let store = BackupStore::new(STORE_S3, config, "").expect("a store");
            let error = S3BackupStore::with_transport(&store, fake.clone())
                .err()
                .expect("a missing required entry");
            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == key),
                "{key}: {error}"
            );
        }

        let mut config = configuration();
        config.insert(S3_ENDPOINT.to_owned(), "ftp://example.test".to_owned());
        let store = BackupStore::new(STORE_S3, config, "").expect("a store");
        let error = S3BackupStore::with_transport(&store, fake.clone())
            .err()
            .expect("a non-http endpoint");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == S3_ENDPOINT),
            "{error}"
        );

        let mut config = configuration();
        config.insert(
            S3_ENDPOINT.to_owned(),
            "http://user:pass@example.test".to_owned(),
        );
        let store = BackupStore::new(STORE_S3, config, "").expect("a store");
        let error = S3BackupStore::with_transport(&store, fake)
            .err()
            .expect("credentials in the endpoint");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == S3_ENDPOINT),
            "{error}"
        );
    }

    #[test]
    fn aws_dates_round_trip_through_parsing() {
        assert_eq!(format_amz_date(1_369_353_600), "20130524T000000Z");
        assert_eq!(parse_amz_date("20130524T000000Z"), Some(1_369_353_600));
        assert_eq!(parse_amz_date("not-a-date"), None);
        assert_eq!(parse_amz_date("20131324T000000Z"), None);
    }
}
