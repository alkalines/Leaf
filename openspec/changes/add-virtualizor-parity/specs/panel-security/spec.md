# Spec Delta

## Purpose

Account and panel access control beyond password login and TOTP activation.

## ADDED Requirements

### Requirement: WebAuthn security keys
A user SHALL register WebAuthn security keys as a second factor, name them, and remove them. Login SHALL accept a registered key as the second factor. A user SHALL be able to disable 2FA with a valid second factor, and an administrator SHALL be able to disable a user's 2FA with the action logged.

#### Scenario: Key registered
- **WHEN** a user registers a security key
- **THEN** login accepts the key as the second factor

#### Scenario: Self-disable with factor
- **WHEN** a user disables 2FA presenting a valid code or key
- **THEN** 2FA is inactive

#### Scenario: Admin disable logged
- **WHEN** an administrator disables a user's 2FA
- **THEN** 2FA is inactive and the action appears in the admin log

### Requirement: Single sign-on
An administrator SHALL enable single sign-on so an authenticated panel session can open a server's console or a node's terminal without a second login, and so WHMCS-style external systems can log a user in through a signed, expiring token.

#### Scenario: Console opens without relogin
- **WHEN** an SSO-authenticated user opens a server console
- **THEN** the console opens with no second login

#### Scenario: Expired SSO token refused
- **WHEN** an SSO token past its expiry is used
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
