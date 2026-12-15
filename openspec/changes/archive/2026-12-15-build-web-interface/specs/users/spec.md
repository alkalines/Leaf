# Spec Delta

## Purpose

Accounts that log into the panel, own servers, and administer the installation.

## ADDED Requirements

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
