# Spec Delta

## Purpose

Authentication: how accounts register and how a user proves identity to the panel, including the second factor.

## ADDED Requirements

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
