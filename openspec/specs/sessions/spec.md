# Sessions Specification

## Purpose

Authentication: how accounts register and how a user proves identity to the panel, including the second factor.

## Requirements

### Requirement: Registration with a hashed password
Registering SHALL create an account from an email and a password, store the password only as a hash, and reject an email already registered.

#### Scenario: Registration succeeds
- **WHEN** a user registers with a new email and a valid password
- **THEN** an account exists for that email and its password verifies against the given one

#### Scenario: Registration with a taken email
- **WHEN** a user registers with an email that already has an account
- **THEN** registration fails with a conflict and no second account is created

### Requirement: Login verifies the password
A login attempt SHALL succeed only when the email exists and the password verifies against the stored hash. A wrong password or unknown email fails the same way, so the failure does not reveal which one was wrong.

#### Scenario: Correct credentials
- **WHEN** the registered user logs in with their email and password
- **THEN** the login succeeds and identifies the user

#### Scenario: Wrong password
- **WHEN** a login is attempted with the right email and a wrong password
- **THEN** the login fails without saying whether the email or the password was wrong

### Requirement: Two-factor as a second gate
When a user has 2FA active, login SHALL require a valid TOTP code after the password; without it the login fails. A user SHALL be able to activate 2FA (receiving a pending secret and otpauth URI, confirmed by a first valid code) and deactivate it with a valid code.

#### Scenario: Login with 2FA active
- **WHEN** a user with active 2FA logs in with the correct password and a valid code
- **THEN** the login succeeds

#### Scenario: Login with 2FA active but no code
- **WHEN** a user with active 2FA logs in with the correct password and no or invalid code
- **THEN** the login fails

#### Scenario: Activating 2FA
- **WHEN** the user requests 2FA activation and then confirms with a first valid code
- **THEN** 2FA becomes active for the account

#### Scenario: Deactivating 2FA
- **WHEN** the user with active 2FA requests deactivation with a valid code
- **THEN** 2FA becomes inactive and the next login needs no code

### Requirement: Password change requires the current password
A logged-in user SHALL be able to change their password by presenting the current one; a wrong current password rejects the change.

#### Scenario: Password change
- **WHEN** the user presents the correct current password and a new one
- **THEN** the stored hash changes and the new password verifies

### Requirement: Sessions over HTTP
`POST /sessions` SHALL log a user in and start a session, requiring a TOTP code when the account has 2FA active; `GET /sessions/current` SHALL return the logged-in user; `DELETE /sessions/current` SHALL log out. A failed login SHALL receive 401 without saying whether the email or the password was wrong.

#### Scenario: Login over HTTP
- **WHEN** the correct email and password are posted to `/sessions`
- **THEN** the response is 200 and the following `GET /sessions/current` returns the user

#### Scenario: Login with 2FA
- **WHEN** the account has 2FA active and the login omits a valid code
- **THEN** the response is 401

#### Scenario: Logout
- **WHEN** the logged-in user deletes the current session
- **THEN** a following `GET /sessions/current` returns 401

### Requirement: Login and registration screens
The interface SHALL offer a login screen and a registration screen. A successful login lands on the authenticated area; a failed login shows an error that does not say whether the email or the password was wrong.

#### Scenario: Login through the interface
- **WHEN** a registered user submits the login form with the right credentials
- **THEN** the interface shows the authenticated area

#### Scenario: Wrong credentials
- **WHEN** the login form is submitted with a wrong password
- **THEN** the screen shows a generic failure and stays on the login screen

#### Scenario: Registration through the interface
- **WHEN** a new user submits the registration form
- **THEN** the account exists and the user can log in with it
