# panel-settings Specification

## Purpose

Runtime settings an administrator changes from the panel without redeploying.

## Requirements

### Requirement: Settings page
An administrator with settings view permission SHALL see the panel's runtime settings grouped by area, including general display, mail, captcha, backup, and miscellaneous options. An administrator with settings update permission SHALL change them. A user without view permission SHALL be refused. Branding and authentication provider configuration were delivered by `overhaul-web-interface` and live in its merged specs.

#### Scenario: Admin reads settings
- **WHEN** an administrator opens settings
- **THEN** the current values appear grouped by area

#### Scenario: Non-admin refused
- **WHEN** a regular user opens settings
- **THEN** the response is 403

### Requirement: Environment locks
A setting SHALL be read-only when the panel's configuration source is marked read-only, when the panel runs in demo mode, or when the process environment defines that setting. Changing a locked setting SHALL be refused. Saving SHALL make new settings effective for subsequent requests and background work. In demo mode the panel SHALL serve read-only accounts keeping only read-only server permissions, refuse token creation, and disable the installer and updater.

#### Scenario: Process environment wins
- **WHEN** the process environment defines the mail host
- **THEN** the field shows that value read-only and the environment value is used

#### Scenario: Demo mode read-only
- **WHEN** the panel runs in demo mode and an administrator tries to save settings
- **THEN** the request is refused

#### Scenario: Save takes effect
- **WHEN** an administrator saves a changed setting
- **THEN** subsequent requests and background work use the new value

#### Scenario: Demo mode restricts accounts
- **WHEN** the panel runs in demo mode
- **THEN** token creation is refused and the installer and updater are unavailable

#### Scenario: Demo permissions restricted
- **WHEN** the panel runs in demo mode
- **THEN** a demo account holds only read-only server permissions

### Requirement: Settings are audited
Each settings save SHALL produce an audit record with the changed keys, with secret values redacted.

#### Scenario: Secret redacted
- **WHEN** an administrator changes the mail password
- **THEN** the audit record names the key without its old or new value

### Requirement: Mail test
An administrator SHALL send a test mail to a configured address and SHALL see the outcome.

#### Scenario: Mail test succeeds
- **WHEN** an administrator sends a test mail
- **THEN** the panel sends a message to the configured address and reports the outcome

#### Scenario: Mail test fails
- **WHEN** the mail transport rejects the test message
- **THEN** the panel reports the failure without changing the saved settings

### Requirement: Operational settings
The settings SHALL include display units, display width, default navigation layout, avatar upload and provider, client allocation and database feature flags, allocation creation and port range, editable server descriptions, file edit limit, transfer batch timeout, backup throttle, and the mail notification toggles for account creation, added and removed subusers, install completion, and reinstall completion.

#### Scenario: Binary prefix applied
- **WHEN** binary prefix display is selected
- **THEN** a server with 2048 MB reports 2 GiB

#### Scenario: Client databases disabled
- **WHEN** the client database feature is disabled
- **THEN** database creation returns 403

#### Scenario: Client allocations configured
- **WHEN** client allocation creation is enabled with a port range
- **THEN** a server can add a new allocation within that range

#### Scenario: File edit limit enforced
- **WHEN** the file edit limit is set to 1 MB and a 2 MB file is read
- **THEN** the read is rejected with 422

#### Scenario: Backup throttle configured
- **WHEN** an administrator sets the backup throttle limit and period
- **THEN** backup creations beyond the limit in the period receive 429

#### Scenario: Transfer batch timeout configured
- **WHEN** an administrator sets the transfer batch timeout to 60 minutes
- **THEN** a batch item waiting longer is marked failed

### Requirement: Operations settings
The settings SHALL include the hide-administrator client details flag, webhook retention and timeout, per-action rate limits and periods, mail notification toggles, the dashboard update entry, and extension safe mode, development mode, import size, hub URL, and hub credentials. Activity retention SHALL NOT be configurable and audit entries SHALL NOT be pruned by settings.

#### Scenario: Activity retention configured
- **WHEN** an administrator looks for activity retention or changes the hide-administrator client details flag
- **THEN** no activity retention control or pruning exists and the hide-administrator flag is saved

#### Scenario: Rate limit configured
- **WHEN** an administrator sets the file pull limit and period
- **THEN** pulls beyond the configured limit in the period receive 429

#### Scenario: Mail toggle respected
- **WHEN** the account-created mail notification is disabled
- **THEN** creating an account sends no notification email

#### Scenario: Update entry hidden
- **WHEN** the dashboard update entry is disabled
- **THEN** the admin dashboard does not show update controls

#### Scenario: Webhook retention configured
- **WHEN** an administrator sets webhook retention to 7 days
- **THEN** delivery records older than 7 days are pruned

#### Scenario: Hub configured
- **WHEN** an administrator sets the extension hub URL and credentials
- **THEN** the extension hub uses the configured endpoint and credentials
