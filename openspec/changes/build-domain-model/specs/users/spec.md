# Spec Delta

## Purpose

Accounts that log into the panel, own servers, and administer the installation.

## ADDED Requirements

### Requirement: User identity
Every user SHALL have a unique id and an email address that identifies the account. The email SHALL be a validated value: an address that cannot be parsed as an email SHALL be rejected when the value object is built.

#### Scenario: Valid email accepted
- **WHEN** the email value object is built from `user@example.com`
- **THEN** the value is accepted and carries the address

#### Scenario: Malformed email rejected
- **WHEN** the email value object is built from `not-an-email`
- **THEN** building the value fails with a validation error

### Requirement: Password stored as a hash
A user record SHALL carry a password hash and SHALL NOT carry a plaintext password.

#### Scenario: Record carries only the hash
- **WHEN** a user is created with a password
- **THEN** the user record stores a hash of that password and no plaintext form of it

### Requirement: Administrative role
A user record SHALL carry a flag marking administrators. The flag distinguishes administrators from regular users on every read of the record.

#### Scenario: Administrator distinguished
- **WHEN** a user record with the administrative flag set is read next to one without it
- **THEN** the two records report different roles
