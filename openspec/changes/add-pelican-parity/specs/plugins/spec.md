# Spec Delta

## Purpose

Installable extensions that add screens, permissions, webhook types, languages, themes, and background behavior without modifying the panel source.

## ADDED Requirements

### Requirement: Extension discovery
The panel SHALL discover extensions from a managed extensions directory, each described by a manifest carrying an identifier, name, author, version, category (extension, theme, or language), compatibility metadata, and optional update source. An identifier SHALL be a lowercase slug matching its directory and SHALL NOT use reserved identifiers. A malformed manifest SHALL produce a failed extension entry rather than crashing the panel.

#### Scenario: Valid extension discovered
- **WHEN** a valid extension directory exists
- **THEN** the extension appears in the list with its manifest fields

#### Scenario: Invalid manifest reported
- **WHEN** an extension's manifest is malformed
- **THEN** the extension appears with a failed status and its message, and the panel still starts

#### Scenario: Identifier mismatch rejected
- **WHEN** an extension's manifest identifier differs from its directory name
- **THEN** the import is rejected

### Requirement: Sandboxed execution
An extension SHALL run in an isolated runtime that cannot read or write panel secrets, the database, the filesystem outside its own directory, or the host network beyond declared capabilities. An extension that fails or crashes SHALL be disabled with its error recorded and SHALL NOT stop the panel.

#### Scenario: Extension crash contained
- **WHEN** an enabled extension crashes
- **THEN** it is marked failed, the error is recorded, and the panel keeps serving

#### Scenario: Undeclared capability refused
- **WHEN** an extension tries to reach the network without declaring that capability
- **THEN** the call is refused

#### Scenario: Panel secrets unreadable
- **WHEN** an extension tries to read panel configuration secrets
- **THEN** access is denied

### Requirement: Extension lifecycle
An administrator with extension permissions SHALL import an extension from an uploaded archive or a URL, install, enable, disable, update, and uninstall it, and reorder load order. Imports SHALL validate the archive against path traversal, size limits, zip bombs, checksum when supplied, and identifier rules, and SHALL replace an existing installation atomically. Enabling SHALL verify compatibility with the panel version and extension API version.

#### Scenario: Import from archive
- **WHEN** an administrator imports a valid extension archive
- **THEN** the extension is stored and appears installed

#### Scenario: Traversal archive rejected
- **WHEN** an archive contains a path escaping the extraction directory
- **THEN** the import is rejected and nothing is written

#### Scenario: Incompatible extension refused
- **WHEN** an extension declares an unsupported API version
- **THEN** enabling it is refused with the reason

#### Scenario: Uninstall removes files
- **WHEN** an administrator uninstalls an extension
- **THEN** its files are removed and its permissions and webhook types are unregistered

### Requirement: Extension points
Enabled extensions SHALL be able to register administrative screens, permissions for roles and subusers, access token resource names, webhook types, language packs, themes, render-hook content, and background tasks, each scoped to the extension's declared capabilities.

#### Scenario: Extension adds permission
- **WHEN** an enabled extension registers a permission
- **THEN** the permission appears in role and token permission lists

#### Scenario: Extension registers webhook type
- **WHEN** an enabled extension registers a webhook type
- **THEN** administrators can select it when configuring webhooks

### Requirement: Extension hub
The panel SHALL browse a configured extension hub, search by category and tag, and install or update extensions from it with checksum verification and configured credentials. Hub failures SHALL leave the installed extensions unchanged.

#### Scenario: Hub search returns results
- **WHEN** an administrator searches the hub
- **THEN** matching extensions appear with their metadata

#### Scenario: Hub install verifies checksum
- **WHEN** an administrator installs a hub extension
- **THEN** the downloaded archive's checksum is verified before installation

#### Scenario: Hub unreachable
- **WHEN** the hub cannot be reached
- **THEN** the browse page reports the failure and installed extensions remain unchanged

### Requirement: Extension status and settings
An extension SHALL carry a status of not installed, disabled, enabled, errored, incompatible, or crashed, with a message when failed. An extension that declares settings SHALL expose a settings form that an administrator with extension permission views and saves. The panel SHALL support a safe mode that loads no extensions and a development mode that surfaces extension errors.

#### Scenario: Safe mode loads nothing
- **WHEN** safe mode is enabled
- **THEN** no extension loads and the panel starts normally

#### Scenario: Extension settings saved
- **WHEN** an administrator saves an extension's settings
- **THEN** the extension reads the saved values

#### Scenario: Errored extension reported
- **WHEN** an enabled extension errors during load
- **THEN** it reports errored with its message and other extensions still load

### Requirement: Extension points for providers and adapters
Enabled extensions SHALL be able to register captcha providers, OAuth providers, avatar providers, backup storage adapters, and egg feature rules, each scoped to the extension's declared capabilities.

#### Scenario: Captcha provider registered
- **WHEN** an enabled extension registers a captcha provider
- **THEN** the provider appears in the captcha settings

#### Scenario: Backup adapter registered
- **WHEN** an enabled extension registers a backup storage adapter
- **THEN** backup hosts can select it
