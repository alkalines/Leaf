# Spec Delta

## REMOVED Requirements

### Requirement: Mail test
**Reason**: Mail transport validation and test mail now belong to the `mail` capability and the admin Mail screen.
**Migration**: Administrators send test mail from the Mail screen using the effective saved mail settings.

## MODIFIED Requirements

### Requirement: Settings page

An administrator with settings view permission SHALL see the panel's runtime settings grouped by area, including general display, captcha, backup, and miscellaneous options, and change them with settings update permission. A user without view permission SHALL be refused. Mail settings SHALL NOT appear in Panel Settings. Branding and authentication provider configuration were delivered by `overhaul-web-interface` and live in its merged specs.

#### Scenario: Admin reads settings

- **WHEN** an administrator opens settings
- **THEN** the current values appear grouped by area without a mail group

#### Scenario: Non-admin refused

- **WHEN** a regular user opens settings
- **THEN** the response is 403

#### Scenario: Mail settings live on the Mail screen

- **WHEN** an administrator opens settings looking for SMTP configuration, mail notification toggles, or email templates
- **THEN** those controls are not present and Mail settings owns them

### Requirement: Operational settings

The settings SHALL include display units, display width, default navigation layout, avatar upload and provider, client allocation and database feature flags, allocation creation and port range, editable server descriptions, file edit limit, transfer batch timeout, and backup throttle.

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

The settings SHALL include activity retention and hide-administrator flag, webhook retention and timeout, per-action rate limits and periods, the dashboard update entry, and extension safe mode, development mode, import size, hub URL, and hub credentials.

#### Scenario: Activity retention configured

- **WHEN** an administrator sets activity retention to 14 days
- **THEN** records older than 14 days are pruned

#### Scenario: Rate limit configured

- **WHEN** an administrator sets the file pull limit and period
- **THEN** pulls beyond the configured limit in the period receive 429

#### Scenario: Update entry hidden

- **WHEN** the dashboard update entry is disabled
- **THEN** the admin dashboard does not show update controls

#### Scenario: Mail toggle respected

- **WHEN** the account-created mail notification is disabled in Mail settings
- **THEN** creating an account sends no notification email

#### Scenario: Webhook retention configured

- **WHEN** an administrator sets webhook retention to 7 days
- **THEN** delivery records older than 7 days are pruned

#### Scenario: Hub configured

- **WHEN** an administrator sets the extension hub URL and credentials
- **THEN** the extension hub uses the configured endpoint and credentials
