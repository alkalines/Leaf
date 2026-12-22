# files Specification

## Purpose

Browsing and editing the filesystem inside a server instance, including archives, permissions, and signed transfers.

## Requirements

### Requirement: Directory listing and search
A user with file read permission SHALL list a directory of their server and search recursively under a root. Listings SHALL report each entry's name, size, type (file, directory, symlink), permissions, and modification time. A missing directory SHALL return 404 and an unreachable node SHALL return an error, never an empty listing.

#### Scenario: List directory
- **WHEN** an owner lists the root directory of a running server
- **THEN** the entries appear with their metadata

#### Scenario: Search finds nested file
- **WHEN** the owner searches for a pattern matching a nested file
- **THEN** the result includes that file's path

#### Scenario: Missing directory
- **WHEN** the owner lists a directory that does not exist
- **THEN** the response is 404

### Requirement: Read and write file contents
A user with file read content permission SHALL read a text file, and a user with file update permission SHALL overwrite it. Reading SHALL refuse files larger than the configured edit limit. Writing SHALL refuse paths outside the server root and entries the node reports as not editable.

#### Scenario: Read and write round trip
- **WHEN** the owner writes new text to a file and reads it back
- **THEN** the read returns the written text

#### Scenario: Large file refused
- **WHEN** the owner tries to read a file above the edit limit
- **THEN** the request is rejected with 422

#### Scenario: Traversal refused
- **WHEN** a write names a path escaping the server root
- **THEN** the request is rejected with 422

### Requirement: File operations
A user with the matching permission SHALL create directories, rename or move entries, copy entries, delete entries, and change mode bits. A user with file archive permission SHALL compress selected entries into an archive and decompress an archive. Deleting SHALL expand wildcard patterns against the current listing.

#### Scenario: Rename file
- **WHEN** the owner renames a file
- **THEN** the old name is gone and the new name appears

#### Scenario: Compress and decompress
- **WHEN** the owner compresses two files and decompresses the archive elsewhere
- **THEN** both files exist in the destination

#### Scenario: Delete wildcard
- **WHEN** the owner deletes `*.log`
- **THEN** matching files are removed and non-matching files remain

#### Scenario: Chmod permission change
- **WHEN** the owner changes a file's mode to 644
- **THEN** the listing reports mode 644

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

### Requirement: Remote pull
A user with file create permission and the pull limit SHALL ask the server to download a URL into a chosen directory and file name, optionally sending a header. Pulls SHALL be rate limited per server.

#### Scenario: Pull creates file
- **WHEN** the owner pulls a reachable URL into the root
- **THEN** the file appears in the listing

#### Scenario: Pull rate limited
- **WHEN** pull requests exceed the per-server limit
- **THEN** excess requests receive 429

### Requirement: File operations are authorized and logged
Every file operation SHALL require the matching server permission or ownership or administration, and SHALL record an activity event naming the operation and affected paths. SFTP access SHALL require the file sftp permission.

#### Scenario: Subuser without file write refused
- **WHEN** a subuser with only file read tries to delete a file
- **THEN** the response is 403

#### Scenario: Operation logged
- **WHEN** the owner deletes a file
- **THEN** a server file delete activity record exists

#### Scenario: SFTP denied without permission
- **WHEN** a subuser without file sftp tries to authenticate over SFTP
- **THEN** the authentication is refused

### Requirement: Incus VM directory listings

The Files page SHALL list directories for an Incus-backed VM from the node's Incus file API, including entries returned inside Incus' JSON response envelope.

#### Scenario: List a VM root directory

- **WHEN** the owner opens Files for a running Incus VM
- **THEN** the root directory entries appear with their names, kinds, sizes, and permissions instead of a provider error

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
