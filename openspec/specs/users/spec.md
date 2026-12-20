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
A user SHALL be an administrator when they hold a role granting administrative permissions or the Root Admin role. Every user read SHALL report whether the user is an administrator. The first registered user SHALL receive Root Admin.

#### Scenario: Administrator distinguished
- **WHEN** a user holding an administrative role is read next to a regular user
- **THEN** the two records report different administrator status

#### Scenario: Role grants administration
- **WHEN** an administrator assigns a role with node view to a regular user
- **THEN** that user is reported as an administrator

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
Administrators SHALL list, inspect, update, and delete users, and assign or remove roles on registration and update. A non-admin calling these endpoints receives 403. Assigning the Root Admin role through the API SHALL be refused.

#### Scenario: Admin lists users
- **WHEN** an administrator lists users
- **THEN** every account appears

#### Scenario: Non-admin refused
- **WHEN** a non-admin calls the user collection endpoints
- **THEN** the response is 403

#### Scenario: Root admin assignment refused
- **WHEN** an administrator assigns the Root Admin role through the API
- **THEN** the response is 403

### Requirement: Account screen
The authenticated area SHALL provide an account screen where the user changes their password (with the current one) and manages 2FA: activation shows the secret as a QR code and asks for a first code; deactivation asks for a code. The screen SHALL also allow changing the username and email (with the current password), choosing language and timezone, setting an avatar, and managing access tokens, SSH keys, passkeys, linked identities, and viewing account activity.

#### Scenario: Changing the password
- **WHEN** the user submits the account form with the current and a new password
- **THEN** the change is confirmed and the new password logs in

#### Scenario: Activating 2FA
- **WHEN** the user starts activation, scans the QR code, and submits a first valid code
- **THEN** the account shows 2FA as active

#### Scenario: Changing username
- **WHEN** the user submits a new username with the current password
- **THEN** the account shows the new username and the old one is free

### Requirement: Admin user management
Administrators SHALL have a screen listing users and allowing edits, including assigning and removing roles. The screen is not reachable by non-admins. Administrators SHALL NOT delete themselves or a user who still owns servers, and SHALL NOT delete or demote the last Root Admin; a non-root administrator SHALL NOT modify or delete a Root Admin. Administrators SHALL be able to send a password reset link to a user.

#### Scenario: Admin lists users
- **WHEN** an administrator opens the users screen
- **THEN** every account appears in the list

#### Scenario: Non-admin has no access
- **WHEN** a non-admin navigates to the admin users route
- **THEN** the interface keeps them out of it

#### Scenario: Owner with servers not deletable
- **WHEN** an administrator deletes a user who owns a server
- **THEN** the request is refused with 409

#### Scenario: Root admin protected
- **WHEN** a non-root administrator tries to edit a Root Admin
- **THEN** the request is refused with 403

#### Scenario: Reset link sent
- **WHEN** an administrator sends a password reset link to a user
- **THEN** the user receives the link and can reset their password with it

### Requirement: Username identity
Every user SHALL have a unique username, stored lowercase and trimmed, usable as an alternative login identifier. An empty or duplicate username SHALL be rejected.

#### Scenario: Username stored lowercase
- **WHEN** a user registers with username `Alice`
- **THEN** the stored username is `alice`

#### Scenario: Duplicate username rejected
- **WHEN** a second user registers with a username already taken
- **THEN** the registration fails with a conflict

#### Scenario: Login with username
- **WHEN** a user logs in with their username and password
- **THEN** the login succeeds

### Requirement: Email change is throttled
A user SHALL change their email only with their current password, at most three times in 24 hours. A change to the same address SHALL NOT count or be logged.

#### Scenario: Change email
- **WHEN** a user submits the correct current password and a new email
- **THEN** the email changes and the next login uses it

#### Scenario: Fourth change refused
- **WHEN** a user tries a fourth email change within 24 hours
- **THEN** the response is 429

#### Scenario: Same email ignored
- **WHEN** a user submits their current email
- **THEN** no change or activity record is produced

### Requirement: Password reset
A user SHALL request a password reset for their email and complete it with a valid time-limited token. A reset token SHALL be single use and SHALL expire. A request for an unknown email SHALL respond the same as for a known one.

#### Scenario: Reset completes
- **WHEN** a user requests a reset and submits a new password with the token
- **THEN** the new password logs in and the token stops working

#### Scenario: Expired token refused
- **WHEN** a reset token is used after expiry
- **THEN** the reset is refused

#### Scenario: Unknown email same response
- **WHEN** a reset is requested for an email with no account
- **THEN** the response is indistinguishable from a known email

### Requirement: Profile preferences
Each user SHALL store a display name, language, timezone, avatar, and display customization values. Invalid preference values SHALL be rejected or replaced with defaults.

#### Scenario: Timezone saved
- **WHEN** a user sets their timezone to `America/Sao_Paulo`
- **THEN** displayed times use that timezone

#### Scenario: Invalid timezone rejected
- **WHEN** a user submits an unknown timezone
- **THEN** the response is 422

### Requirement: External identity
A user SHALL optionally carry an external identifier, unique across users, and a flag marking the account as managed externally. An externally managed account SHALL have username, email, and password changes refused in the panel. An administrator SHALL look up a user by their external identifier.

#### Scenario: External identifier unique
- **WHEN** a second user is saved with an external identifier already in use
- **THEN** the save fails with a conflict

#### Scenario: Externally managed account locked
- **WHEN** an externally managed user tries to change their email in the panel
- **THEN** the request is refused with 403

#### Scenario: User found by external id
- **WHEN** an administrator requests the user with external identifier `ext-1`
- **THEN** the matching user is returned

#### Scenario: Unknown external id
- **WHEN** no user carries the requested external identifier
- **THEN** the response is 404

### Requirement: Avatar providers
The installation SHALL configure an avatar provider of generated avatars, gravatar, or uploaded images. Generated avatars SHALL be deterministic Boring Avatars geometric avatars seeded by the account identity and tinted from the installation's primary and accent colors. When uploads are enabled a user SHALL upload and remove their own avatar; otherwise the chosen provider supplies it.

#### Scenario: Upload avatar when enabled
- **WHEN** uploads are enabled and a user uploads an image
- **THEN** the account shows the uploaded avatar

#### Scenario: Provider used when uploads disabled
- **WHEN** uploads are disabled
- **THEN** the avatar comes from the configured provider and upload is refused

### Requirement: Operator user management command
The panel SHALL provide an operator command for creating, editing, deleting, and granting Root Admin to accounts without the web interface. Creating an account SHALL accept an email, a password, and optional username, display name, and admin flag. Editing SHALL change email, username, display name, password, or admin status. Deleting SHALL refuse an account that still owns servers or the last Root Admin. An operator password reset SHALL revoke the account's device sessions.

#### Scenario: Create an administrator
- **WHEN** an operator creates an account with the admin flag
- **THEN** the account exists with Root Admin

#### Scenario: Operator password reset revokes sessions
- **WHEN** an operator sets a new password for an account
- **THEN** the new password logs in and the account's device sessions are revoked

#### Scenario: Delete account with servers refused
- **WHEN** an operator deletes an account that still owns a server
- **THEN** the command fails without deleting the account

#### Scenario: Last Root Admin protected
- **WHEN** an operator tries to delete the last Root Admin
- **THEN** the command fails without deleting the account
