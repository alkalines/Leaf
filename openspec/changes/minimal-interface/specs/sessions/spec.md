# Spec Delta

## MODIFIED Requirements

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
