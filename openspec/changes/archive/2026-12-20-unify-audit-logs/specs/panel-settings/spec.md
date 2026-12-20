# Spec Delta

## MODIFIED Requirements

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
