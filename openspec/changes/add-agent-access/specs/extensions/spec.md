# Spec Delta

## Purpose

The administrative interface for the panel's extension host: extension host and hub settings, installed extension lifecycle and settings, extension-contributed admin screens and render hooks, and how extension-contributed capabilities and extension management integrate with MCP and CLI agent access without duplicating backend rules. Extension discovery, sandboxing, archive validation, hub download, and extension-point runtime behavior remain owned by the `plugins` spec.

## ADDED Requirements

### Requirement: Extensions administration screen

The admin interface SHALL offer an Extensions management screen under Settings to sessions holding extension read permission (`ExtensionList` or `ExtensionView`) and panel settings read permission (`SettingsView` or `SettingsList`). The screen SHALL NOT be offered to sessions lacking those read permissions.

#### Scenario: Permitted session sees the Extensions screen

- **WHEN** a session holds extension read permission and panel settings read permission
- **THEN** the Extensions entry appears under Settings and opens the management screen

#### Scenario: Unpermitted session is not offered Extensions

- **WHEN** a session lacks extension read permission
- **THEN** the Settings navigation does not offer Extensions and the screen is not reachable

### Requirement: Extensions control gating

The Extensions screen SHALL require `ExtensionCreate` for import and install, `ExtensionUpdate` for enable, disable, update, reorder, and settings changes, `ExtensionDelete` for uninstall, and `SettingsUpdate` for host and hub settings. Root Admin SHALL bypass these checks, controls the session cannot use SHALL be hidden or disabled, and API refusals SHALL surface as errors instead of success.

#### Scenario: Read-only session keeps the screen readable

- **WHEN** a session holds read permission but lacks `ExtensionCreate`, `ExtensionUpdate`, `ExtensionDelete`, or `SettingsUpdate`
- **THEN** the screen lists extensions and settings, and controls for actions the session cannot perform are hidden or disabled

#### Scenario: API refusal is surfaced

- **WHEN** an offered extension action is refused by the API
- **THEN** the screen shows the API error and does not report success

#### Scenario: Root Admin has every control

- **WHEN** a Root Admin opens the Extensions screen
- **THEN** every lifecycle, hub, and settings control is available

### Requirement: Extension host settings

The Extensions screen SHALL display and save the extension host settings: safe mode, development mode, and import size limit in bytes, through the panel settings API. When the environment marks settings read-only or in demo mode, the screen SHALL state that settings are read-only and SHALL disable saving.

#### Scenario: Host settings saved

- **WHEN** an administrator changes safe mode, development mode, or the import size limit and saves
- **THEN** the settings are persisted and the screen shows the saved values after reload

#### Scenario: Safe mode takes effect

- **WHEN** safe mode is enabled and saved
- **THEN** no extension loads, the panel starts normally, and enabling an extension through the API is refused with 409

#### Scenario: Development mode surfaces errors

- **WHEN** development mode is enabled and an extension fails
- **THEN** the extension error is surfaced in its status message

#### Scenario: Import size limit enforced

- **WHEN** the import size limit is set and an archive larger than the limit is imported
- **THEN** the import is rejected with 422 and no extension is installed

#### Scenario: Locked settings are read-only

- **WHEN** the environment reports settings as read-only or in demo mode
- **THEN** the screen explains that settings are read-only and disables the save control

### Requirement: Extension hub configuration

The Extensions screen SHALL display the extension hub URL, username, and token state, and SHALL save them through the panel settings API. The hub token SHALL be write-only: reads SHALL report only whether a token is stored, a blank token field SHALL preserve the stored token, and a new value SHALL replace it. When no hub URL is configured, the hub browse area SHALL prompt for setup and SHALL NOT query the hub.

#### Scenario: Stored token is indicated without revealing it

- **WHEN** a hub token is stored and an administrator opens the Extensions screen
- **THEN** the screen indicates that a token is stored and does not display the token value

#### Scenario: Blank token field preserves the stored token

- **WHEN** an administrator saves hub settings with the token field left blank
- **THEN** the previously stored token remains in use and the stored indicator remains

#### Scenario: New token replaces the stored token

- **WHEN** an administrator enters a new token and saves hub settings
- **THEN** the new token is stored, the token field is cleared, and later reads show only that a token is stored

#### Scenario: Unconfigured hub prompts for setup

- **WHEN** the hub URL is empty
- **THEN** the hub area shows a prompt to configure a hub URL and makes no hub request

#### Scenario: Hub requests use configured settings

- **WHEN** an administrator configures the hub URL, username, and token
- **THEN** hub browse and install requests use the configured endpoint and credentials

### Requirement: Installed extensions list

The Extensions screen SHALL list installed and discovered extensions in a table showing name and identifier, version and available update, category, lifecycle status with failure message, and load order, with search and category filtering.

#### Scenario: Installed list shows extension state

- **WHEN** an administrator opens the Extensions screen
- **THEN** each extension shows its name, identifier, version, update availability, category, status and message, and load order, and search and category filters narrow the list

### Requirement: Extension lifecycle actions

With the matching permission the Extensions screen SHALL support importing a ZIP archive with an optional SHA-256 checksum, installing from a URL with an optional checksum, enabling and disabling, updating from the update source when an update is available, updating from an uploaded archive, reordering load order, and uninstalling after a confirmation that states settings and files are removed.

#### Scenario: Import archive succeeds

- **WHEN** an administrator with `ExtensionCreate` imports a valid ZIP archive with a matching checksum
- **THEN** the extension is imported and appears in the installed list

#### Scenario: Rejected archive reports an error

- **WHEN** an import archive is invalid, oversized, or fails its checksum
- **THEN** the screen shows the API error and the installed list is unchanged

#### Scenario: Install from URL

- **WHEN** an administrator with `ExtensionCreate` submits a valid archive URL and optional checksum
- **THEN** the extension is installed and appears in the installed list

#### Scenario: Enable and disable toggle state

- **WHEN** an administrator with `ExtensionUpdate` enables or disables an extension
- **THEN** the extension's enabled state and status update to the API result

#### Scenario: Update from source and archive

- **WHEN** an extension reports an available update and an administrator with `ExtensionUpdate` updates it from the source or an uploaded archive
- **THEN** the extension is replaced with the new version and the update indicator clears

#### Scenario: Reorder load order

- **WHEN** an administrator with `ExtensionUpdate` moves an extension up or down
- **THEN** the new load order is saved and the first and last entries cannot move past their boundaries

#### Scenario: Uninstall requires confirmation

- **WHEN** an administrator with `ExtensionDelete` chooses Uninstall
- **THEN** a confirmation states that the extension's settings and files are removed, cancel leaves the extension installed, and confirming removes it from the list

#### Scenario: Lifecycle controls follow permissions

- **WHEN** a session lacks `ExtensionCreate`, `ExtensionUpdate`, or `ExtensionDelete`
- **THEN** the matching import, install, enable, disable, update, reorder, settings save, and uninstall controls are hidden or disabled

### Requirement: Extension settings form

The Extensions screen SHALL display the declared settings form for an extension with each field's label, current value, and default, SHALL state when an extension declares no settings, and SHALL save changed values when the session holds `ExtensionUpdate`.

#### Scenario: Extension settings form

- **WHEN** an administrator views an extension's settings
- **THEN** the form shows the declared fields with their current values and defaults and states when the extension declares no settings

#### Scenario: Extension settings saved

- **WHEN** an administrator with `ExtensionUpdate` changes a value and saves the extension's settings
- **THEN** the API stores the changed values and the form shows the saved values

### Requirement: Extension action failure handling

A failed extension action SHALL surface the API error and SHALL leave the displayed list consistent with the API state.

#### Scenario: Failed action leaves state consistent

- **WHEN** an extension lifecycle or settings action fails
- **THEN** the screen shows the API error and the displayed extension list still matches the API state

### Requirement: Extension hub browsing

When a hub URL is configured, the Extensions screen SHALL browse and search the hub with category and tag filters, showing name, identifier, version, category, and tags. With `ExtensionCreate` the screen SHALL offer install for hub entries that are not installed; with `ExtensionUpdate` the screen SHALL offer update for hub entries that are installed. A hub failure SHALL surface an error and leave installed extensions unchanged.

#### Scenario: Hub browse and search

- **WHEN** an administrator opens the hub area with a configured hub URL
- **THEN** hub entries appear with their metadata and search, category, and tag filters narrow the results

#### Scenario: Install action for uninstalled entry

- **WHEN** a hub entry is not installed and the session holds `ExtensionCreate`
- **THEN** the entry offers install and a successful install adds it to the installed list

#### Scenario: Update action for installed entry

- **WHEN** a hub entry is installed and the session holds `ExtensionUpdate`
- **THEN** the entry offers update instead of install and a successful update replaces the installed extension

#### Scenario: Hub failure leaves installations unchanged

- **WHEN** the hub cannot be reached or rejects a request
- **THEN** the screen shows the error and installed extensions remain unchanged

### Requirement: Extension admin screens

After a session is established, the panel SHALL load active extension point contributions from `/api/v1/extensions/points` and expose extension-contributed admin screens. Extension admin screens SHALL appear in administration navigation filtered by the session's permissions, SHALL be reachable at their declared routes, and SHALL refuse unauthorized sessions with a permission message.

#### Scenario: Extension admin screen appears for a permitted session

- **WHEN** an enabled extension registers an admin screen and the session holds its required permission
- **THEN** the administration navigation includes the screen and its route renders the screen

#### Scenario: Extension admin screen is refused without permission

- **WHEN** a session lacks the permission required by an extension admin screen
- **THEN** the navigation does not include the screen and visiting its route shows a permission message

### Requirement: Extension render hooks

Render hook contributions SHALL render at the named positions `footer-start`, `footer-end`, `header-actions`, `header-widgets`, `page-components`, `server-tabs`, `console-widgets`, and `form-steps` in the shells, auth layout, two-factor dialog, console page, and server layout. When no session exists, the interface SHALL NOT load contributions.

#### Scenario: Render hook content renders at its position

- **WHEN** an enabled extension contributes content to a render hook position
- **THEN** the content appears at that position in the matching shell or screen

#### Scenario: Contributions load only with a session

- **WHEN** no session exists
- **THEN** the interface does not load extension point contributions and renders no extension screens or hooks

### Requirement: Unknown extension route fallback

A route that no extension admin screen declares SHALL fall back to Not found.

#### Scenario: Unknown extension route falls back

- **WHEN** a session visits a route that no extension admin screen declares
- **THEN** the interface shows Not found

### Requirement: Extension administration audit and secret handling

Every administrative extension change SHALL be recorded in the audit log with the actor, extension identifier, action, and changed fields or version where applicable, covering import, install, enable, disable, update, hub install, hub update, reorder, settings update, and uninstall. The hub token SHALL NOT be returned by reads, displayed after entry, or written to the audit log or application logs.

#### Scenario: Lifecycle actions are audited

- **WHEN** an administrator imports, installs, enables, disables, updates, reorders, or uninstalls an extension
- **THEN** an audit entry records the actor, extension identifier, action, and outcome

#### Scenario: Extension settings change is audited

- **WHEN** an administrator saves an extension's settings
- **THEN** an audit entry records the actor, extension identifier, and changed fields

#### Scenario: Hub token never leaks

- **WHEN** an administrator saves or reads hub settings or triggers an audited extension action
- **THEN** the hub token does not appear in the response, the interface after save, the audit log, or application logs

### Requirement: Extension capabilities in agent access

MCP tools and CLI commands that target an extension-contributed capability SHALL invoke the same extension application services and SHALL require the contributing extension to be enabled and not in safe mode. The acting owner SHALL currently hold the permission the operation declares, including extension-registered permissions; an MCP key allowlist SHALL NOT grant a permission the owner lacks.

#### Scenario: Extension-contributed operation follows owner permission

- **WHEN** an enabled extension contributes an operation requiring an extension-registered permission and the API key owner holds that permission
- **THEN** the MCP tool or CLI command runs through the same application service and returns the same result as the HTTP API

#### Scenario: Extension permission missing refuses agent call

- **WHEN** an MCP key's allowlist includes a tool for an extension-contributed capability but the key owner lacks the required extension-registered permission
- **THEN** the call is refused with 403 and no state changes

### Requirement: Extension changes update agent capabilities

Disabling or uninstalling an extension SHALL remove its contributed operations and permissions from subsequent agent calls. Extension-contributed admin screens and render hooks SHALL remain interface contributions and SHALL NOT be exposed as MCP tools or CLI commands.

#### Scenario: Disabled extension removes agent capability

- **WHEN** an extension that contributed an agent operation is disabled or safe mode is enabled
- **THEN** the contributed operation is unavailable to subsequent MCP and CLI calls

#### Scenario: Uninstall removes extension contributions

- **WHEN** an extension that registered a permission or operation is uninstalled
- **THEN** its contributed permission and operation are no longer available to agents and are refused

#### Scenario: Interface contributions stay out of agent catalogs

- **WHEN** the MCP tool catalog and CLI command catalog are inspected
- **THEN** extension admin screens and render hooks are not exposed as tools or commands

### Requirement: Extension management in agent catalog

Extension lifecycle operations added to the shared agent operation catalog SHALL require `ExtensionList`, `ExtensionView`, `ExtensionCreate`, `ExtensionUpdate`, or `ExtensionDelete` as appropriate and SHALL produce the same validation, safe-mode refusal, and audit behavior as the HTTP API.

#### Scenario: Extension management through agent catalog follows extension permissions

- **WHEN** an extension lifecycle operation is exposed in the shared agent catalog and the owner lacks the matching `Extension*` permission
- **THEN** the call is refused with 403 and no extension changes

#### Scenario: Extension management through agent catalog is audited

- **WHEN** an extension lifecycle operation exposed in the shared agent catalog succeeds
- **THEN** the audit log records the same actor, extension, action, and outcome as the HTTP API