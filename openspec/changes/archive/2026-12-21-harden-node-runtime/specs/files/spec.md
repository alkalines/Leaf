# Spec Delta

## MODIFIED Requirements

### Requirement: Signed download and upload

The panel SHALL return short-lived panel-signed asymmetric grants for downloading a file and for uploading one. Each grant SHALL be scoped to one server, one path where applicable, one action, and one size, and SHALL expire after a configured lifetime. The node SHALL verify the grant with public verification material, and file bytes SHALL travel through the node tunnel. Uploads SHALL be refused above the node's upload size limit.

#### Scenario: Download through signed URL

- **WHEN** the owner requests a download URL for a file and fetches it
- **THEN** the response body is the file's content streamed through the panel tunnel

#### Scenario: Expired URL refused

- **WHEN** a signed URL is used after its expiry
- **THEN** the request is refused with 403

#### Scenario: Oversized upload refused

- **WHEN** an upload exceeds the node's upload limit
- **THEN** the upload is aborted and the file is not stored

#### Scenario: Node holds no signing secret

- **WHEN** the node verifies a file grant
- **THEN** it uses only public verification material and no shared HMAC secret

## ADDED Requirements

### Requirement: Streamed file transfer through the node tunnel

File reads, writes, uploads, and downloads SHALL stream in bounded chunks through the node tunnel with cancellation and size limits. Paths SHALL be validated at the panel and confined inside the instance root at the node.

#### Scenario: Large read streams

- **WHEN** a user downloads a file larger than one frame
- **THEN** the node sends bounded chunks over the tunnel and the panel streams them to the user

#### Scenario: Cancellation stops the transfer

- **WHEN** the client cancels a transfer
- **THEN** the panel cancels the tunnel stream and the node stops reading or writing

#### Scenario: Traversal rejected at both ends

- **WHEN** a request names a path escaping the instance root
- **THEN** both the panel and the node reject it

#### Scenario: Size limit enforced while streaming

- **WHEN** an upload exceeds the configured limit mid-stream
- **THEN** the node stops accepting chunks and the file is not committed
