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
When a user has 2FA active, login SHALL require a valid second factor after the password through a challenge step before the session is authenticated. A user SHALL activate 2FA (pending secret and otpauth URI, confirmed by a first valid code), deactivate it with a valid code, and use single-use recovery codes. Two-factor SHALL be optional unless the installation requires it for administrators or all users.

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

#### Scenario: Recovery code login
- **WHEN** a user with active 2FA logs in with the password and an unused recovery code
- **THEN** the login succeeds and the code is consumed

#### Scenario: Required 2FA enforced for admins
- **WHEN** the installation requires 2FA for administrators and an administrator without 2FA logs in
- **THEN** the login proceeds only to a setup step and no other admin endpoint is allowed

#### Scenario: Email MFA login
- **WHEN** a user with email MFA enabled logs in with the correct password
- **THEN** a code is sent to their email and the login completes only with that code

### Requirement: Password change requires the current password
A logged-in user SHALL be able to change their password by presenting the current one; a wrong current password rejects the change.

#### Scenario: Password change
- **WHEN** the user presents the correct current password and a new one
- **THEN** the stored hash changes and the new password verifies

### Requirement: Sessions over HTTP
`POST /sessions` SHALL log in with email or username and password; when 2FA is active it SHALL return a challenge instead of a session, completed through `POST /sessions/verifications`. `GET /sessions/current` SHALL return the logged-in user; `DELETE /sessions/current` SHALL log out. `GET /sessions` SHALL list device sessions and `DELETE /sessions/{id}` SHALL revoke one. A failed login SHALL receive 401 without revealing which field was wrong.

#### Scenario: Login over HTTP
- **WHEN** the correct email and password are posted to `/sessions`
- **THEN** the response is 200 and the following `GET /sessions/current` returns the user

#### Scenario: Login with 2FA
- **WHEN** the account has 2FA active and the login omits a valid code
- **THEN** the response is 202 with a challenge and `GET /sessions/current` returns 401

#### Scenario: Logout
- **WHEN** the logged-in user deletes the current session
- **THEN** a following `GET /sessions/current` returns 401

#### Scenario: Revoke device over HTTP
- **WHEN** the user deletes another of their device sessions
- **THEN** the response is 204 and that session stops authenticating

### Requirement: Login and registration screens
The interface SHALL offer a sign-in view with email or username and password in the same form, no remember-me option, and an explicit "Sign in with SSO" action; submitting the standard form SHALL NOT call SSO discovery. It SHALL also offer a registration view. A successful login lands on the authenticated area, a login needing a second factor routes to a two-factor challenge view before authentication, and a failed login shows an error that does not name the wrong field.

#### Scenario: Login through the interface
- **WHEN** a registered user submits the sign-in form with the right email or username and password
- **THEN** the interface shows the authenticated area

#### Scenario: No remember-me option
- **WHEN** a visitor opens the sign-in view
- **THEN** the form shows email or username and password without a remember-me control

#### Scenario: Wrong credentials
- **WHEN** the login form is submitted with a wrong password
- **THEN** the screen shows a generic failure and stays on the login screen

#### Scenario: Registration through the interface
- **WHEN** a new user submits the registration form
- **THEN** the account exists and the user can log in with it

### Requirement: Device session management
Each login SHALL create a tracked device session with name, address, user agent, creation time, and last active time. Users SHALL list, rename, revoke, and revoke other sessions; a revoked session SHALL stop authenticating. Sessions SHALL survive panel restarts; remembered sessions expire after an absolute period and non-remembered sessions after inactivity. Sign-in, two-factor verification, and SSO SHALL create remembered sessions with a persistent cookie `Max-Age`.

#### Scenario: List sessions
- **WHEN** a user logs in from two clients and lists sessions
- **THEN** both sessions appear with their user agents and last active times

#### Scenario: Revoke another session
- **WHEN** a user revokes one of their sessions
- **THEN** that client's next request is unauthenticated while the current session keeps working

#### Scenario: Session survives restart
- **WHEN** the panel restarts while a user is logged in
- **THEN** the session still authenticates requests

#### Scenario: Browser restart keeps the session
- **WHEN** a signed-in user closes and reopens the browser before the session's absolute expiry
- **THEN** the browser presents the persistent session cookie and the user remains authenticated

#### Scenario: Remembered session expires
- **WHEN** a remembered session is past its configured absolute expiry
- **THEN** its next request is unauthenticated

#### Scenario: Inactive session expires
- **WHEN** a non-remembered session has been inactive beyond the configured period
- **THEN** its next request is unauthenticated

### Requirement: Credential changes revoke other sessions
Changing or resetting a password SHALL revoke every other device session of the user while keeping the session that performed the change. A password reset SHALL revoke all existing sessions.

#### Scenario: Password change signs out others
- **WHEN** a user changes their password from one device
- **THEN** their other sessions stop authenticating

#### Scenario: Reset signs out all
- **WHEN** a user completes a password reset
- **THEN** all existing sessions stop authenticating

### Requirement: Required two-factor levels
The installation SHALL configure two-factor requirement as none, administrators only, or all users. A user covered by the requirement without active two-factor SHALL be allowed only to complete setup and logout; every other authenticated endpoint SHALL refuse with 403.

#### Scenario: All users required
- **WHEN** the requirement is all users and a regular user without two-factor logs in
- **THEN** only two-factor setup and logout are allowed

#### Scenario: Setup completes access
- **WHEN** the user activates two-factor with a valid code
- **THEN** other endpoints are allowed

### Requirement: Login captcha
When a captcha provider is configured, login and registration SHALL require a valid captcha response and SHALL reject requests without one or with an invalid one with 422 and a captcha error.

#### Scenario: Missing captcha rejected
- **WHEN** captcha is enabled and a login omits the captcha response
- **THEN** the response is 422

#### Scenario: Valid captcha accepted
- **WHEN** captcha is enabled and a login includes a valid response
- **THEN** the login proceeds normally
