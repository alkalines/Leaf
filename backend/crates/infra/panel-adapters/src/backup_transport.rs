//! S3-compatible multipart transport for the panel's remote backup endpoints.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use domain_backups::BackupStorageAccess;
use hmac::{Hmac, KeyInit, Mac};
use leaf_kernel::error::DomainError;
use sha2::{Digest, Sha256};
use url::Url;

type HmacSha256 = Hmac<Sha256>;

const S3_ENDPOINT: &str = "endpoint";
const S3_BUCKET: &str = "bucket";
const S3_REGION: &str = "region";
const S3_ACCESS_KEY: &str = "access_key";
const S3_SECRET_KEY: &str = "secret_key";
const S3_SESSION_TOKEN: &str = "session_token";
const S3_DEFAULT_REGION: &str = "us-east-1";
type SignedRequest = (String, BTreeMap<String, String>, Vec<u8>);
/// The panel's S3 multipart transport, backed by `reqwest`.
#[derive(Debug, Clone, Default)]
pub struct S3BackupTransport;

struct Store {
    scheme: String,
    host: String,
    base_path: String,
    bucket: String,
    region: String,
    access_key: String,
    secret_key: String,
    session_token: Option<String>,
}

impl Store {
    fn from_configuration(configuration: &BTreeMap<String, String>) -> Result<Self, DomainError> {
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
        let access_key = required(configuration, S3_ACCESS_KEY)?.to_owned();
        let secret_key = required(configuration, S3_SECRET_KEY)?.to_owned();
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
            access_key,
            secret_key,
            session_token,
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

    fn signed_request(
        &self,
        method: &str,
        path: &str,
        query: &str,
        body: Vec<u8>,
    ) -> Result<SignedRequest, DomainError> {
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
        Ok((url, headers, body))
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

async fn send(
    url: &str,
    method: &str,
    headers: &BTreeMap<String, String>,
    body: Vec<u8>,
) -> Result<(u16, Vec<u8>), DomainError> {
    let client = reqwest::Client::new();
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|error| DomainError::unavailable(format!("backup store: {error}")))?;
    let mut builder = client.request(method, url);
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    if !body.is_empty() {
        builder = builder.body(body);
    }
    let response = builder
        .send()
        .await
        .map_err(|error| DomainError::unavailable(format!("backup store: {error}")))?;
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|error| DomainError::unavailable(format!("backup store: {error}")))?
        .to_vec();
    Ok((status, body))
}

fn expect_success(status: u16, operation: &str) -> Result<(), DomainError> {
    match status {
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

#[async_trait]
impl BackupStorageAccess for S3BackupTransport {
    async fn start_multipart(
        &self,
        configuration: &BTreeMap<String, String>,
        location: &str,
    ) -> Result<String, DomainError> {
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
        let query = canonical_query(&[("uploads".to_owned(), String::new())]);
        let (url, headers, body) = store.signed_request("POST", &path, &query, Vec::new())?;
        let (status, response) = send(&url, "POST", &headers, body).await?;
        expect_success(status, "start a multipart upload")?;
        let text = String::from_utf8_lossy(&response);
        xml_values(&text, "UploadId")
            .into_iter()
            .next()
            .ok_or_else(|| DomainError::unavailable("backup store answered without an upload id"))
    }

    fn presign_upload_part(
        &self,
        configuration: &BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
        part_number: u32,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
        let part_number = part_number.to_string();
        store.presign(
            "PUT",
            &path,
            &[
                ("partNumber", part_number.as_str()),
                ("uploadId", upload_id),
            ],
            expires_seconds,
        )
    }

    fn presign_upload(
        &self,
        configuration: &BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
        store.presign("PUT", &path, &[], expires_seconds)
    }

    fn presign_download(
        &self,
        configuration: &BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
        store.presign("GET", &path, &[], expires_seconds)
    }

    fn presign_delete(
        &self,
        configuration: &BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
        store.presign("DELETE", &path, &[], expires_seconds)
    }
    async fn complete_multipart(
        &self,
        configuration: &BTreeMap<String, String>,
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
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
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
        let (url, headers, body) =
            store.signed_request("POST", &path, &query, body.into_bytes())?;
        let (status, _) = send(&url, "POST", &headers, body).await?;
        expect_success(status, "complete a multipart upload")
    }

    async fn abort_multipart(
        &self,
        configuration: &BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
    ) -> Result<(), DomainError> {
        let store = Store::from_configuration(configuration)?;
        let location = parse_location(location)?;
        let path = store.object_path(&location);
        let query = canonical_query(&[("uploadId".to_owned(), upload_id.to_owned())]);
        let (url, headers, body) = store.signed_request("DELETE", &path, &query, Vec::new())?;
        let (status, _) = send(&url, "DELETE", &headers, body).await?;
        expect_success(status, "abort a multipart upload")
    }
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

fn parse_location(location: &str) -> Result<String, DomainError> {
    if location.trim().is_empty() {
        return Err(DomainError::validation("location", "must not be blank"));
    }
    if location.contains('\0') || location.contains('\\') || location.contains(':') {
        return Err(DomainError::validation(
            "location",
            "must not contain a NUL byte, a colon, or a backslash",
        ));
    }
    let trimmed = location.trim_start_matches('/');
    if trimmed.ends_with('/') {
        return Err(DomainError::validation("location", "must name an archive"));
    }
    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        match part {
            "" => {
                return Err(DomainError::validation(
                    "location",
                    "must not contain an empty segment",
                ));
            }
            "." | ".." => {
                return Err(DomainError::validation(
                    "location",
                    "must not escape the store",
                ));
            }
            other => parts.push(other),
        }
    }
    Ok(parts.join("/"))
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
        values.push(after[..end].to_owned());
        rest = &after[end + close.len()..];
    }
    values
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
