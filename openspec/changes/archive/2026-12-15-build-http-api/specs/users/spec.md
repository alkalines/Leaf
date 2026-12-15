# Spec Delta

## Purpose

Accounts that log into the panel, own servers, and administer the installation.

## ADDED Requirements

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
