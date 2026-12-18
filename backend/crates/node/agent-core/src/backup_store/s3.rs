//! S3-compatible backup store using signed HTTP requests.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use hmac::{Hmac, KeyInit, Mac};
use leaf_kernel::error::DomainError;
use sha2::{Digest, Sha256};
use url::Url;

use super::{BackupStoreAdapter, parse_location, parse_prefix};
use crate::backups::BackupStore;

/// The configuration key naming the S3-compatible endpoint.
pub const S3_ENDPOINT: &str = "endpoint";
/// The configuration key naming the bucket.
pub const S3_BUCKET: &str = "bucket";
/// The configuration key naming the signing region.
pub const S3_REGION: &str = "region";
/// The configuration key holding the access key id.
pub const S3_ACCESS_KEY: &str = "access_key";
/// The configuration key holding the secret access key.
pub const S3_SECRET_KEY: &str = "secret_key";
/// The configuration key holding an optional session token.
pub const S3_SESSION_TOKEN: &str = "session_token";
/// The region used when the configuration does not name one.
pub const S3_DEFAULT_REGION: &str = "us-east-1";

type HmacSha256 = Hmac<Sha256>;

/// One signed HTTP request the S3 adapter sends.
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

/// The HTTP transport the S3 adapter sends signed requests through.
#[async_trait]
pub trait S3Transport: Send + Sync {
    /// Send one signed request, returning the response or a transport reason.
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

/// Archives kept in an S3-compatible bucket.
#[derive(Clone)]
pub struct S3BackupStore {
    scheme: String,
    host: String,
    base_path: String,
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    session_token: Option<String>,
    transport: Arc<dyn S3Transport>,
}

impl S3BackupStore {
    /// Build the adapter from a store descriptor's configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required entry is missing or
    /// malformed, or [`DomainError::Unavailable`] when the HTTP client cannot
    /// be built.
    pub fn from_store(store: &BackupStore) -> Result<Self, DomainError> {
        let transport: Arc<dyn S3Transport> = Arc::new(ReqwestS3Transport::new()?);
        Self::with_transport(store, transport)
    }

    /// Build the adapter over an explicit transport, for tests.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required entry is missing or
    /// malformed.
    pub fn with_transport(
        store: &BackupStore,
        transport: Arc<dyn S3Transport>,
    ) -> Result<Self, DomainError> {
        let configuration = store.configuration();
        let endpoint = required(configuration, S3_ENDPOINT)?;
        let (scheme, host, base_path) = parse_endpoint(endpoint)?;

        let bucket = required(configuration, S3_BUCKET)?;
        if bucket.contains('/') || bucket.chars().any(char::is_whitespace) {
            return Err(DomainError::validation(
                S3_BUCKET,
                "must not contain slashes or whitespace",
            ));
        }

        let region = configuration
            .get(S3_REGION)
            .map(String::as_str)
            .map(str::trim)
            .filter(|region| !region.is_empty())
            .unwrap_or(S3_DEFAULT_REGION)
            .to_owned();
        let access_key = required(configuration, S3_ACCESS_KEY)?;
        let secret_key = required(configuration, S3_SECRET_KEY)?;
        let session_token = configuration
            .get(S3_SESSION_TOKEN)
            .map(String::as_str)
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(ToOwned::to_owned);

        Ok(Self {
            scheme,
            host,
            base_path,
            bucket: bucket.to_owned(),
            region,
            access_key: access_key.to_owned(),
            secret_key: secret_key.to_owned(),
            session_token,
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

    fn bucket_path(&self) -> String {
        format!("{}/{}", self.base_path, uri_encode(&self.bucket, true))
    }

    fn signed_request(
        &self,
        method: &str,
        path: &str,
        query: &str,
        body: Vec<u8>,
    ) -> Result<S3Request, DomainError> {
        let payload_hash = hex_encode(&Sha256::digest(&body));
        let amz_date = amz_date_now();
        let mut headers = BTreeMap::new();
        headers.insert("host".to_owned(), self.host.clone());
        headers.insert("x-amz-content-sha256".to_owned(), payload_hash.clone());
        headers.insert("x-amz-date".to_owned(), amz_date.clone());
        if let Some(token) = &self.session_token {
            headers.insert("x-amz-security-token".to_owned(), token.clone());
        }
        let authorization = sign(&SignatureRequest {
            method,
            canonical_uri: path,
            canonical_query: query,
            headers: &headers,
            payload_hash: &payload_hash,
            amz_date: &amz_date,
            region: &self.region,
            access_key: &self.access_key,
            secret_key: &self.secret_key,
        })?;
        headers.insert("authorization".to_owned(), authorization);
        let url = if query.is_empty() {
            format!("{}://{}{path}", self.scheme, self.host)
        } else {
            format!("{}://{}{path}?{query}", self.scheme, self.host)
        };
        Ok(S3Request {
            method: method.to_owned(),
            url,
            headers,
            body,
        })
    }

    async fn send(&self, request: S3Request) -> Result<S3Response, DomainError> {
        self.transport
            .send(request)
            .await
            .map_err(|reason| DomainError::unavailable(format!("backup store: {reason}")))
    }

    /// Start a multipart upload for `location`, returning the S3 upload id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location,
    /// [`DomainError::Unavailable`] when S3 refuses or cannot be reached, or
    /// [`DomainError::Forbidden`] when the credentials are rejected.
    pub async fn create_multipart_upload(&self, location: &str) -> Result<String, DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let query = canonical_query(&[("uploads".to_owned(), String::new())]);
        let request = self.signed_request("POST", &path, &query, Vec::new())?;
        let response = self.send(request).await?;
        expect_success(&response, "start a multipart upload")?;
        let body = String::from_utf8_lossy(&response.body);
        xml_values(&body, "UploadId")
            .into_iter()
            .next()
            .ok_or_else(|| DomainError::unavailable("backup store answered without an upload id"))
    }

    /// Presign the URL for one part of a multipart upload.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location or
    /// [`DomainError::Unavailable`] when the signing key cannot be derived.
    pub fn presign_upload_part(
        &self,
        location: &str,
        upload_id: &str,
        part_number: u32,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let part_number = part_number.to_string();
        self.presign(
            "PUT",
            &path,
            &[
                ("partNumber", part_number.as_str()),
                ("uploadId", upload_id),
            ],
            expires_seconds,
        )
    }

    /// Presign a GET for the archive at `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location or
    /// [`DomainError::Unavailable`] when the signing key cannot be derived.
    pub fn presign_get(&self, location: &str, expires_seconds: u64) -> Result<String, DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        self.presign("GET", &path, &[], expires_seconds)
    }

    /// Complete a multipart upload with the parts the node uploaded.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location or an empty
    /// part list, [`DomainError::Forbidden`] when the credentials are
    /// rejected, and [`DomainError::Unavailable`] when S3 refuses or cannot be
    /// reached.
    pub async fn complete_multipart_upload(
        &self,
        location: &str,
        upload_id: &str,
        parts: &[(u32, String)],
    ) -> Result<(), DomainError> {
        if parts.is_empty() {
            return Err(DomainError::validation(
                "parts",
                "a completed multipart upload needs at least one part",
            ));
        }
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let mut body = String::from("<CompleteMultipartUpload>");
        for (number, etag) in parts {
            let _ = write!(
                body,
                "<Part><PartNumber>{number}</PartNumber><ETag>{}</ETag></Part>",
                xml_escape(etag)
            );
        }
        body.push_str("</CompleteMultipartUpload>");
        let query = canonical_query(&[("uploadId".to_owned(), upload_id.to_owned())]);
        let request = self.signed_request("POST", &path, &query, body.into_bytes())?;
        let response = self.send(request).await?;
        expect_success(&response, "complete a multipart upload")
    }

    /// Abort a multipart upload, discarding any parts already uploaded.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location and
    /// [`DomainError::NotFound`] when S3 no longer knows the upload.
    pub async fn abort_multipart_upload(
        &self,
        location: &str,
        upload_id: &str,
    ) -> Result<(), DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let query = canonical_query(&[("uploadId".to_owned(), upload_id.to_owned())]);
        let request = self.signed_request("DELETE", &path, &query, Vec::new())?;
        let response = self.send(request).await?;
        expect_success(&response, "abort a multipart upload")
    }

    fn presign(
        &self,
        method: &str,
        path: &str,
        extra_query: &[(&str, &str)],
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        let amz_date = amz_date_now();
        let date = amz_date.get(..8).unwrap_or(&amz_date).to_owned();
        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let mut pairs: Vec<(String, String)> = extra_query
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        pairs.push(("X-Amz-Algorithm".to_owned(), "AWS4-HMAC-SHA256".to_owned()));
        pairs.push((
            "X-Amz-Credential".to_owned(),
            format!("{}/{scope}", self.access_key),
        ));
        pairs.push(("X-Amz-Date".to_owned(), amz_date.clone()));
        pairs.push(("X-Amz-Expires".to_owned(), expires_seconds.to_string()));
        pairs.push(("X-Amz-SignedHeaders".to_owned(), "host".to_owned()));
        if let Some(token) = &self.session_token {
            pairs.push(("X-Amz-Security-Token".to_owned(), token.clone()));
        }
        let canonical_query = canonical_query(&pairs);
        let canonical_request = format!(
            "{method}\n{path}\n{canonical_query}\nhost:{}\n\nhost\nUNSIGNED-PAYLOAD",
            self.host
        );
        let canonical_hash = hex_encode(&Sha256::digest(canonical_request.as_bytes()));
        let string_to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{canonical_hash}");
        let signing_key = signing_key(&self.secret_key, &date, &self.region)?;
        let signature = hex_encode(&hmac(&signing_key, string_to_sign.as_bytes())?);
        Ok(format!(
            "{}://{}{path}?{canonical_query}&X-Amz-Signature={signature}",
            self.scheme, self.host
        ))
    }
}

#[async_trait]
impl BackupStoreAdapter for S3BackupStore {
    async fn put(&self, location: &str, bytes: &[u8]) -> Result<(), DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let request = self.signed_request("PUT", &path, "", bytes.to_vec())?;
        let response = self.send(request).await?;
        expect_success(&response, "write")
    }

    async fn get(&self, location: &str) -> Result<Vec<u8>, DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let request = self.signed_request("GET", &path, "", Vec::new())?;
        let response = self.send(request).await?;
        expect_success(&response, "read")?;
        Ok(response.body)
    }

    async fn delete(&self, location: &str) -> Result<(), DomainError> {
        let location = parse_location(location)?;
        let path = self.object_path(&location);
        let request = self.signed_request("DELETE", &path, "", Vec::new())?;
        let response = self.send(request).await?;
        expect_success(&response, "delete")
    }

    async fn list(&self, prefix: &str) -> Result<Vec<String>, DomainError> {
        let prefix = parse_prefix(prefix)?;
        let path = self.bucket_path();
        let mut continuation: Option<String> = None;
        let mut locations = Vec::new();
        loop {
            let query = list_query(&prefix, continuation.as_deref());
            let request = self.signed_request("GET", &path, &query, Vec::new())?;
            let response = self.send(request).await?;
            expect_success(&response, "list")?;
            let body = String::from_utf8_lossy(&response.body);
            locations.extend(xml_values(&body, "Key"));
            let truncated = xml_values(&body, "IsTruncated")
                .first()
                .is_some_and(|value| value.eq_ignore_ascii_case("true"));
            if !truncated {
                break;
            }
            let Some(token) = xml_values(&body, "NextContinuationToken")
                .into_iter()
                .next()
            else {
                break;
            };
            continuation = Some(token);
        }
        locations.sort();
        Ok(locations)
    }
}

fn canonical_query(pairs: &[(String, String)]) -> String {
    let mut encoded: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| (uri_encode(key, true), uri_encode(value, true)))
        .collect();
    encoded.sort();
    encoded
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

struct SignatureRequest<'a> {
    method: &'a str,
    canonical_uri: &'a str,
    canonical_query: &'a str,
    headers: &'a BTreeMap<String, String>,
    payload_hash: &'a str,
    amz_date: &'a str,
    region: &'a str,
    access_key: &'a str,
    secret_key: &'a str,
}

fn sign(request: &SignatureRequest<'_>) -> Result<String, DomainError> {
    let signed_headers = request
        .headers
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(";");
    let mut canonical_headers = String::new();
    for (name, value) in request.headers {
        canonical_headers.push_str(name);
        canonical_headers.push(':');
        canonical_headers.push_str(value.trim());
        canonical_headers.push('\n');
    }
    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        request.method,
        request.canonical_uri,
        request.canonical_query,
        canonical_headers,
        signed_headers,
        request.payload_hash
    );
    let date = request.amz_date.get(..8).unwrap_or(request.amz_date);
    let scope = format!("{date}/{}/s3/aws4_request", request.region);
    let canonical_hash = hex_encode(&Sha256::digest(canonical_request.as_bytes()));
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{canonical_hash}",
        request.amz_date
    );
    let signing_key = signing_key(request.secret_key, date, request.region)?;
    let signature = hex_encode(&hmac(&signing_key, string_to_sign.as_bytes())?);
    Ok(format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        request.access_key
    ))
}

fn signing_key(secret: &str, date: &str, region: &str) -> Result<Vec<u8>, DomainError> {
    let k_date = hmac(format!("AWS4{secret}").as_bytes(), date.as_bytes())?;
    let k_region = hmac(&k_date, region.as_bytes())?;
    let k_service = hmac(&k_region, b"s3")?;
    hmac(&k_service, b"aws4_request")
}

fn hmac(key: &[u8], data: &[u8]) -> Result<Vec<u8>, DomainError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| DomainError::unavailable("backup store signing key"))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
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

fn list_query(prefix: &str, continuation: Option<&str>) -> String {
    let mut pairs = vec![(uri_encode("list-type", true), uri_encode("2", true))];
    if !prefix.is_empty() {
        pairs.push((uri_encode("prefix", true), uri_encode(prefix, true)));
    }
    if let Some(token) = continuation {
        pairs.push((
            uri_encode("continuation-token", true),
            uri_encode(token, true),
        ));
    }
    pairs.sort();
    pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn xml_values(body: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut values = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else {
            break;
        };
        values.push(unescape_xml(&after[..end]));
        rest = &after[end + close.len()..];
    }
    values
}

fn unescape_xml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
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

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}

fn amz_date_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    format_amz_date(seconds)
}

fn format_amz_date(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let time = seconds % 86_400;
    let hour = time / 3_600;
    let minute = (time % 3_600) / 60;
    let second = time % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use sha2::{Digest, Sha256};
    use url::Url;

    use super::*;
    use crate::backup_store::run_backup_store_contract;
    use crate::backups::STORE_S3;

    const TEST_BUCKET: &str = "test-bucket";

    fn configuration() -> BTreeMap<String, String> {
        BTreeMap::from([
            (S3_ENDPOINT.to_owned(), "http://127.0.0.1:9000".to_owned()),
            (S3_BUCKET.to_owned(), TEST_BUCKET.to_owned()),
            (S3_ACCESS_KEY.to_owned(), "AKIAEXAMPLE".to_owned()),
            (S3_SECRET_KEY.to_owned(), "secret-key".to_owned()),
        ])
    }

    #[derive(Default)]
    struct FakeS3 {
        objects: Mutex<BTreeMap<String, Vec<u8>>>,
        requests: Mutex<Vec<S3Request>>,
        fail_status: Mutex<Option<u16>>,
        transport_error: Mutex<Option<String>>,
        page_size: Mutex<Option<usize>>,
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

        fn with_page_size(page_size: usize) -> Self {
            let fake = Self::default();
            *fake.page_size.lock().expect("no test panics") = Some(page_size);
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

        fn list_objects(&self, url: &Url) -> S3Response {
            let query: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
            let prefix = query.get("prefix").cloned().unwrap_or_default();
            let offset: usize = query
                .get("continuation-token")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let mut keys: Vec<String> = self
                .objects
                .lock()
                .expect("no test panics")
                .keys()
                .filter(|key| key.starts_with(&prefix))
                .cloned()
                .collect();
            keys.sort();
            let page_size = self
                .page_size
                .lock()
                .expect("no test panics")
                .unwrap_or(usize::MAX);
            let end = keys.len().min(offset.saturating_add(page_size));
            let page = if offset < keys.len() {
                &keys[offset..end]
            } else {
                &[]
            };
            let truncated = end < keys.len();
            let mut xml = String::from("<ListBucketResult>");
            for key in page {
                write!(xml, "<Contents><Key>{}</Key></Contents>", escape_xml(key))
                    .expect("writing to a string");
            }
            write!(xml, "<IsTruncated>{truncated}</IsTruncated>").expect("writing to a string");
            if truncated {
                write!(xml, "<NextContinuationToken>{end}</NextContinuationToken>")
                    .expect("writing to a string");
            }
            xml.push_str("</ListBucketResult>");
            S3Response {
                status: 200,
                body: xml.into_bytes(),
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
            let query = url.query().unwrap_or_default().to_owned();
            Ok(match request.method.as_str() {
                "PUT" => self.put_object(&path, request.body),
                "POST" if query == "uploads=" || query == "uploads" => S3Response {
                    status: 200,
                    body: b"<InitiateMultipartUploadResult><UploadId>upload-1</UploadId></InitiateMultipartUploadResult>"
                        .to_vec(),
                },
                "POST" if query.contains("uploadId=") => S3Response {
                    status: 200,
                    body: Vec::new(),
                },
                "GET" if path == format!("/{TEST_BUCKET}") => self.list_objects(&url),
                "GET" => self.get_object(&path),
                "DELETE" if query.contains("uploadId=") => S3Response {
                    status: 204,
                    body: Vec::new(),
                },
                "DELETE" => self.delete_object(&path),
                _ => S3Response {
                    status: 400,
                    body: Vec::new(),
                },
            })
        }
    }

    fn escape_xml(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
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
    async fn the_s3_adapter_honours_the_store_contract() {
        let fake = Arc::new(FakeS3::default());
        let store = adapter(fake.clone());
        let shared: Arc<dyn BackupStoreAdapter> = Arc::new(store);

        run_backup_store_contract(move || shared.clone()).await;

        let requests = fake.requests();
        let put = requests
            .iter()
            .find(|request| request.method == "PUT")
            .expect("a put request");
        assert!(
            put.url
                .starts_with("http://127.0.0.1:9000/test-bucket/backups/")
        );
        let authorization = put.headers.get("authorization").expect("a signature");
        assert!(authorization.starts_with("AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/"));
        assert!(authorization.contains("/us-east-1/s3/aws4_request"));
        assert!(authorization.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"));
        let date = put.headers.get("x-amz-date").expect("a date");
        assert_eq!(date.len(), 16);
        assert!(date.ends_with('Z'));
        let body_hash = put
            .headers
            .get("x-amz-content-sha256")
            .expect("a payload hash");
        assert_eq!(body_hash, &hex_encode(&Sha256::digest(&put.body)));
    }

    #[tokio::test]
    async fn s3_list_pages_and_decodes_keys() {
        let fake = Arc::new(FakeS3::with_page_size(1));
        let store = adapter(fake);
        store
            .put("backups/a&b.tar.gz", b"one")
            .await
            .expect("putting a");
        store
            .put("backups/c d.tar.gz", b"two")
            .await
            .expect("putting c");
        store
            .put("other/e.tar.gz", b"three")
            .await
            .expect("putting e");

        let listed = store.list("backups/").await.expect("listing the prefix");
        assert_eq!(
            listed,
            vec![
                "backups/a&b.tar.gz".to_owned(),
                "backups/c d.tar.gz".to_owned()
            ]
        );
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
        let error = adapter.list("").await.expect_err("an unreachable list");
        assert!(matches!(error, DomainError::Unavailable(_)), "{error}");

        let adapter = self::adapter(Arc::new(FakeS3::default()));
        let error = adapter
            .delete("backups/missing.tar.gz")
            .await
            .expect_err("a missing delete");
        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn s3_multipart_upload_presigns_parts_and_completes() {
        let fake = Arc::new(FakeS3::default());
        let store = adapter(fake.clone());

        let upload_id = store
            .create_multipart_upload("backups/one.tar.gz")
            .await
            .expect("starting a multipart upload");
        assert_eq!(upload_id, "upload-1");

        let part = store
            .presign_upload_part("backups/one.tar.gz", &upload_id, 2, 900)
            .expect("presigning a part");
        assert!(part.starts_with(
            "http://127.0.0.1:9000/test-bucket/backups/one.tar.gz?X-Amz-Algorithm=AWS4-HMAC-SHA256"
        ));
        assert!(part.contains("partNumber=2"));
        assert!(part.contains("uploadId=upload-1"));
        assert!(part.contains("X-Amz-Expires=900"));
        assert!(part.contains("X-Amz-Signature="));

        let download = store
            .presign_get("backups/one.tar.gz", 60)
            .expect("presigning a download");
        assert!(download.contains("X-Amz-Signature="));
        assert!(download.contains("X-Amz-Expires=60"));
        assert!(!download.contains("partNumber="));

        store
            .complete_multipart_upload(
                "backups/one.tar.gz",
                &upload_id,
                &[(1, "\"etag-1\"".to_owned()), (2, "\"etag-2\"".to_owned())],
            )
            .await
            .expect("completing the upload");
        store
            .abort_multipart_upload("backups/one.tar.gz", &upload_id)
            .await
            .expect("aborting the upload");

        let requests = fake.requests();
        let create = requests
            .iter()
            .find(|request| request.method == "POST" && request.url.contains("uploads="))
            .expect("a create request");
        assert!(create.headers.contains_key("authorization"));
        let complete = requests
            .iter()
            .find(|request| request.method == "POST" && request.url.contains("uploadId="))
            .expect("a complete request");
        let body = String::from_utf8_lossy(&complete.body);
        assert!(body.contains("<PartNumber>1</PartNumber>"));
        assert!(body.contains("<ETag>&quot;etag-1&quot;</ETag>"));
        let abort = requests
            .iter()
            .find(|request| request.method == "DELETE" && request.url.contains("uploadId="))
            .expect("an abort request");
        assert!(abort.url.contains("uploadId=upload-1"));
    }

    #[test]
    fn s3_configuration_is_validated() {
        let fake: Arc<dyn S3Transport> = Arc::new(FakeS3::default());
        for key in [S3_ENDPOINT, S3_BUCKET, S3_ACCESS_KEY, S3_SECRET_KEY] {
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
    fn signatures_match_the_aws_sigv4_example() {
        let mut headers = BTreeMap::new();
        headers.insert(
            "host".to_owned(),
            "examplebucket.s3.amazonaws.com".to_owned(),
        );
        headers.insert("range".to_owned(), "bytes=0-9".to_owned());
        headers.insert(
            "x-amz-content-sha256".to_owned(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_owned(),
        );
        headers.insert("x-amz-date".to_owned(), "20130524T000000Z".to_owned());
        let authorization = sign(&SignatureRequest {
            method: "GET",
            canonical_uri: "/test.txt",
            canonical_query: "",
            headers: &headers,
            payload_hash: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            amz_date: "20130524T000000Z",
            region: "us-east-1",
            access_key: "AKIAIOSFODNN7EXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        })
        .expect("a signature");
        assert!(authorization.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request"
        ));
        assert!(authorization.contains("SignedHeaders=host;range;x-amz-content-sha256;x-amz-date"));
        assert!(
            authorization.ends_with(
                "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
            ),
            "{authorization}"
        );
    }

    #[test]
    fn aws_dates_are_formatted_in_utc() {
        assert_eq!(format_amz_date(1_369_353_600), "20130524T000000Z");
    }
}
