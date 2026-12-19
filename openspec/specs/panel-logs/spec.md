# panel-logs Specification

## Purpose

Reading, downloading, deleting, and uploading the panel's log files and collecting node diagnostics from the admin area.

## Requirements

### Requirement: Log listing and viewing
An administrator with panel log view permission SHALL list the panel's log files with level counts, view a file's tail, and download a file. Listing and viewing SHALL NOT modify files.

#### Scenario: List logs
- **WHEN** an administrator opens the logs page
- **THEN** each log file appears with its level counts

#### Scenario: View log tail
- **WHEN** an administrator views a log file
- **THEN** its most recent lines appear

#### Scenario: Download log
- **WHEN** an administrator downloads a log file
- **THEN** the response returns the file's contents

#### Scenario: Non-admin refused
- **WHEN** a regular user opens the logs page
- **THEN** the response is 403

### Requirement: Log deletion
An administrator with panel log delete permission SHALL delete a log file or a selection of files. A user without that permission SHALL NOT delete logs.

#### Scenario: Delete one log
- **WHEN** an administrator deletes a log file
- **THEN** the file no longer appears in the listing

#### Scenario: View-only user cannot delete
- **WHEN** a user with only panel log view tries to delete a log
- **THEN** the response is 403

### Requirement: Panel log upload
An administrator SHALL upload a panel log file to the configured support endpoint and SHALL receive the returned link.

#### Scenario: Panel log uploaded
- **WHEN** an administrator uploads a panel log file
- **THEN** the panel reports the returned link

#### Scenario: Upload failure reported
- **WHEN** the support endpoint cannot be reached
- **THEN** the panel reports the failure and leaves the log file unchanged

### Requirement: Node diagnostics
An administrator SHALL collect diagnostics from a node, including recent log lines and endpoint information, and view them. Diagnostics SHALL be redacted of secrets before display.

#### Scenario: Collect diagnostics
- **WHEN** an administrator requests diagnostics from a reachable node
- **THEN** log lines and endpoint information appear with secrets redacted

#### Scenario: Unreachable node
- **WHEN** the node cannot be reached
- **THEN** the request reports the node as unreachable instead of returning empty diagnostics
