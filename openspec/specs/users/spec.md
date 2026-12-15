# Users Specification

## Purpose

Accounts that log into the panel, own servers, and administer the installation.

## Requirements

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

### Requirement: Users persist across restarts
The system SHALL store users durably so that a user created before a restart can be found by id and by email afterwards. Saving a user with an email that another stored user already has SHALL fail, so an email identifies at most one account.

#### Scenario: User survives a restart
- **WHEN** a user is saved and the system restarts
- **THEN** the user can be found by id and by email with the same fields

#### Scenario: Duplicate email rejected
- **WHEN** a second user is saved with the email of an existing user
- **THEN** the save fails with a conflict error

### Requirement: Registration and self-service over HTTP
`POST /users` SHALL register an account; `GET /users/me` SHALL return the logged-in user; `PATCH /users/me` SHALL update it; `PUT /users/me/password` SHALL change the password requiring the current one; 2FA endpoints SHALL activate, confirm, and deactivate the second factor. Self-service never requires the user to state their own id.

#### Scenario: Register then read self
- **WHEN** an account is registered via `POST /users` and the new user logs in and calls `GET /users/me`
- **THEN** both calls succeed and `me` returns the registered account

#### Scenario: Password change over HTTP
- **WHEN** the correct current password and a new one are put to `/users/me/password`
- **THEN** the next login works with the new password

### Requirement: Admin management of users
Administrators SHALL list, inspect, update, and delete users, and may set the admin flag on registration and update. A non-admin calling these endpoints receives 403.

#### Scenario: Admin lists users
- **WHEN** an administrator lists users
- **THEN** every account appears

#### Scenario: Non-admin refused
- **WHEN** a non-admin calls the user collection endpoints
- **THEN** the response is 403

### Requirement: Account screen
The authenticated area SHALL provide an account screen where the user changes their password (with the current one) and manages 2FA: activation shows the secret as a QR code and asks for a first code; deactivation asks for a code.

#### Scenario: Changing the password
- **WHEN** the user submits the account form with the current and a new password
- **THEN** the change is confirmed and the new password logs in

#### Scenario: Activating 2FA
- **WHEN** the user starts activation, scans the QR code, and submits a first valid code
- **THEN** the account shows 2FA as active

### Requirement: Admin user management
Administrators SHALL have a screen listing users and allowing edits, including the admin flag. The screen is not reachable by non-admins.

#### Scenario: Admin lists users
- **WHEN** an administrator opens the users screen
- **THEN** every account appears in the list

#### Scenario: Non-admin has no access
- **WHEN** a non-admin navigates to the admin users route
- **THEN** the interface keeps them out of it
