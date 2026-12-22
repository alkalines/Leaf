# Spec Delta

## ADDED Requirements

### Requirement: File transfer relay fallback

When the browser cannot reach the node's data endpoint, the panel SHALL relay file downloads and uploads over its own signed routes, connecting to the node's data port with its own client certificate. The page SHALL fall back without asking the user, with one direct attempt and one relay attempt. A node setting SHALL choose `fallback`, `always`, or `never`.

#### Scenario: Download falls back to the panel

- **WHEN** the browser cannot reach the node's data URL for a download and the node's policy is `fallback`
- **THEN** the panel relays the file from the node to the browser

#### Scenario: Upload falls back to the panel

- **WHEN** the browser cannot reach the node's data URL for an upload and the node's policy is `fallback`
- **THEN** the panel relays the upload to the node and the file is stored

#### Scenario: Direct-only node refuses relay

- **WHEN** the node's policy is `never` and the browser cannot reach the data URL
- **THEN** the transfer fails and the panel does not relay it

#### Scenario: Both paths fail

- **WHEN** the direct attempt and the relay both fail
- **THEN** the transfer fails with a connection error

## MODIFIED Requirements

### Requirement: Signed download and upload

The panel SHALL return short-lived signed URLs for downloading a file and for uploading one. Each URL SHALL be scoped to one server, one path where applicable, and one action, and SHALL expire after a configured lifetime. When the node's data endpoint is reachable and its policy allows direct access, the signed URL SHALL point at the node's data URL with a ticket; otherwise the panel SHALL serve the transfer itself as a relay. Uploads SHALL be refused above the node's upload size limit.

#### Scenario: Download through signed URL

- **WHEN** the owner requests a download URL for a file and fetches it
- **THEN** the response body is the file's content

#### Scenario: Expired URL refused

- **WHEN** a signed URL is used after its expiry
- **THEN** the request is refused with 403

#### Scenario: Oversized upload refused

- **WHEN** an upload exceeds the node's upload limit
- **THEN** the upload is aborted and the file is not stored

#### Scenario: Direct signed URL handed out

- **WHEN** the owner requests a download URL on a node whose data endpoint is reachable and whose policy allows direct access
- **THEN** the signed URL points at the node's data URL with a ticket
