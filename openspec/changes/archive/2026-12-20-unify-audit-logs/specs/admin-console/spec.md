# Spec Delta

## ADDED Requirements

### Requirement: Audit Logs screen
The administration area SHALL provide a permission-gated Audit Logs screen at `/admin/audit-logs` under Monitoring that stacks the audit ledger, the live Tasks queue, Alerts, and Panel logs as sections without page-level tabs. Legacy `/admin/activity-logs`, `/admin/activity`, `/admin/operations`, and `/admin/logs` routes SHALL redirect to `/admin/audit-logs`. The screen SHALL NOT render a separate Activity section or any delete, prune, or edit control for audit entries.

#### Scenario: Administrator opens Audit Logs
- **WHEN** an administrator holding `log list` opens `/admin/audit-logs`
- **THEN** the audit ledger, live Tasks queue, Alerts, and Panel logs sections appear according to permissions

#### Scenario: Legacy activity route redirects
- **WHEN** an administrator opens `/admin/activity-logs` or `/admin/activity`
- **THEN** the interface redirects to `/admin/audit-logs`

#### Scenario: Audit section hidden without permission
- **WHEN** an administrator lacks `log list`
- **THEN** the Audit Logs section and navigation entry are not offered and the audit endpoint is not requested

#### Scenario: Live Tasks queue only
- **WHEN** an administrator opens the Tasks section
- **THEN** only queued and running tasks are requested and completed task history is absent
