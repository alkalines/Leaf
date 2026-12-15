# Spec Delta

## Purpose

Accounts that log into the panel, own servers, and administer the installation.

## ADDED Requirements

### Requirement: Users persist across restarts
The system SHALL store users durably so that a user created before a restart can be found by id and by email afterwards. Saving a user with an email that another stored user already has SHALL fail, so an email identifies at most one account.

#### Scenario: User survives a restart
- **WHEN** a user is saved and the system restarts
- **THEN** the user can be found by id and by email with the same fields

#### Scenario: Duplicate email rejected
- **WHEN** a second user is saved with the email of an existing user
- **THEN** the save fails with a conflict error
