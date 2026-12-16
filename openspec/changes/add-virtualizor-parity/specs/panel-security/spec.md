# Spec Delta

## Purpose

Account and panel access control beyond password login and TOTP activation: email second factors, directory login, social login, login throttling, single sign-on, user sessions, and password reset.

## ADDED Requirements

### Requirement: Email second factor
An administrator SHALL enable email one-time codes as a second factor. When enabled, a user with the factor active SHALL receive a single-use time-limited code by email after the password step, and login SHALL require that code. An administrator SHALL disable a user's two-factor authentication, with the action recorded in the admin log.

#### Scenario: Email code completes login
- **WHEN** a user with the email second factor active submits the correct password and the emailed code
- **THEN** the login succeeds

#### Scenario: Expired or reused code refused
- **WHEN** the emailed code is used after expiry or a second time
- **THEN** the login fails

#### Scenario: Admin disable logged
- **WHEN** an administrator disables a user's two-factor authentication
- **THEN** two-factor is inactive for the user and the action appears in the admin log

### Requirement: LDAP authentication
An administrator SHALL enable LDAP authentication with a server address, port (389 or 636 with secure LDAP), bind distinguished name, bind password, and user search base. When enabled, administrator and user login SHALL authenticate against the LDAP server and resolve the matching local account by email. Missing required LDAP fields SHALL be rejected with 422.

#### Scenario: LDAP login succeeds
- **WHEN** LDAP authentication is enabled and a user presents valid directory credentials
- **THEN** the login succeeds as the local account with that email

#### Scenario: LDAP login fails
- **WHEN** a user presents invalid directory credentials
- **THEN** the login fails

#### Scenario: Incomplete LDAP configuration rejected
- **WHEN** an administrator enables LDAP without the server, bind identity, or search base
- **THEN** the response is 422

### Requirement: Social login
An administrator SHALL enable registration and login through an external social identity provider with a client id, client secret, and callback URL. Enabling the provider without a client id and secret SHALL be rejected with 422.

#### Scenario: Social login configured
- **WHEN** an administrator saves a client id, client secret, and callback URL
- **THEN** the provider is offered on the login screen

#### Scenario: Incomplete social login configuration rejected
- **WHEN** an administrator enables social login without a client id or client secret
- **THEN** the response is 422

### Requirement: Login throttling
An administrator SHALL set the maximum failed login attempts and the ban duration. After the configured number of failed attempts from an address or account, further logins SHALL be refused for the ban duration and the refusal SHALL state the wait time.

#### Scenario: Ban after repeated failures
- **WHEN** a login fails more times than the configured attempt limit
- **THEN** the next attempt is refused with the remaining ban time

#### Scenario: Login works after the ban expires
- **WHEN** the ban duration elapses and the correct credentials are presented
- **THEN** the login succeeds

### Requirement: Single sign-on
An authenticated panel session SHALL open a server's console or a node's terminal without a second login through a session handoff. An external system SHALL log a user in through a signed, expiring token; a token past its expiry or with an invalid signature SHALL be refused.

#### Scenario: Console opens without relogin
- **WHEN** an SSO-authenticated user opens a server console
- **THEN** the console opens with no second login

#### Scenario: Expired SSO token refused
- **WHEN** an SSO token past its expiry is used
- **THEN** the login is refused

#### Scenario: Forged token refused
- **WHEN** an SSO token with an invalid signature is presented
- **THEN** the login is refused

### Requirement: User sessions and password reset
A user SHALL list their active sessions with device and address and SHALL revoke any of them. Password reset SHALL be available by email with a single-use, expiring token, and a reset SHALL revoke other sessions.

#### Scenario: Session revoked
- **WHEN** a user revokes another device's session
- **THEN** that session no longer authenticates

#### Scenario: Password reset by token
- **WHEN** a user resets the password through the emailed token
- **THEN** the new password works and other sessions are revoked

#### Scenario: Reused reset token refused
- **WHEN** the reset token is used a second time
- **THEN** the request is refused
