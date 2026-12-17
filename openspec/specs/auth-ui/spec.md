# Auth UI Specification

## Purpose

The authentication and account-settings interface built on Better Auth UI components, adapted directly to the panel API hooks.

## Requirements

### Requirement: Interface components use the panel API directly
The interface SHALL connect the auth and settings components to the panel's REST API through the panel's own hooks and generated client, without a Better Auth client compatibility layer. The interface SHALL map panel API errors into each component's error surface and SHALL NOT require a Better Auth server.

#### Scenario: Sign-in through the adapted components
- **WHEN** a user submits valid credentials in the sign-in view
- **THEN** the panel API login is called and the session becomes authenticated

#### Scenario: API error surfaced
- **WHEN** the panel API rejects a sign-in with 401
- **THEN** the sign-in view shows a generic failure without revealing whether the email or password was wrong

#### Scenario: No Better Auth server required
- **WHEN** the panel runs without any Better Auth server process
- **THEN** the authentication views still complete sign-in, sign-up, and settings flows

### Requirement: Auth views use the standard Better Auth UI layout
Every authentication view SHALL render its card full width within the standard narrow centered Better Auth UI column, keeping the site branding and attribution footer visible around it.

#### Scenario: Sign-in card uses the standard width
- **WHEN** a visitor opens the sign-in view
- **THEN** the sign-in card spans the full width of the standard narrow auth column

#### Scenario: Sign-up card uses the standard width
- **WHEN** a visitor opens the registration view
- **THEN** the registration card spans the full width of the standard narrow auth column

### Requirement: Email or username sign-in
The sign-in view SHALL accept either an email address or a username as the identifier, along with a password, and SHALL offer a registration link.

#### Scenario: Sign in with email
- **WHEN** a user enters a registered email and correct password
- **THEN** the login succeeds and the interface shows the authenticated area

#### Scenario: Sign in with username
- **WHEN** a user enters a registered username and correct password
- **THEN** the login succeeds and the interface shows the authenticated area

#### Scenario: Registration link navigates
- **WHEN** the user follows the registration link from the sign-in view
- **THEN** the registration view is shown

### Requirement: Registration view
The registration view SHALL collect email, username, password, and display name, create the account, and sign the user in on success. Username availability SHALL be checked before submission.

#### Scenario: Register and sign in
- **WHEN** a new user completes the registration form with available values
- **THEN** the account is created and the interface shows the authenticated area

#### Scenario: Taken username reported
- **WHEN** the user enters a username already in use
- **THEN** the field reports that the username is taken and submission is prevented

### Requirement: Two-factor challenge view
When password sign-in requires a second factor, the interface SHALL route to a two-factor challenge view offering the enabled methods (authenticator code, emailed code, backup code) and preserve the post-login destination. The session SHALL NOT be considered authenticated until the challenge completes.

#### Scenario: Challenge after password
- **WHEN** a user with active two-factor submits the correct password
- **THEN** the interface routes to the challenge view and no authenticated session exists yet

#### Scenario: Authenticator code completes sign-in
- **WHEN** the user submits a valid authenticator code in the challenge view
- **THEN** the session becomes authenticated and the user reaches the preserved destination

#### Scenario: Backup code completes sign-in
- **WHEN** the user submits an unused backup code in the challenge view
- **THEN** the session becomes authenticated and the code is consumed

### Requirement: Two-factor settings card
The account security settings SHALL provide a two-factor card where the user enables an authenticator app by scanning a QR code and confirming a first code, views and regenerates backup codes, enables email-code second factor, and disables two-factor with a valid code.

#### Scenario: Enable authenticator
- **WHEN** the user starts enrollment, scans the QR code, and confirms a first valid code
- **THEN** two-factor shows as active and backup codes are offered

#### Scenario: Disable with code
- **WHEN** the user disables two-factor with a valid code
- **THEN** two-factor becomes inactive

### Requirement: Password reset and email verification views
The interface SHALL provide a forgot-password view that requests a reset and a reset view that completes it with a token, plus an email-verification result view for a verification link. Unknown-email reset requests SHALL show the same confirmation as known ones.

#### Scenario: Reset flow completes
- **WHEN** a user requests a reset and submits a new password with the received token
- **THEN** the password changes and the user can sign in with it

#### Scenario: Unknown email reset response identical
- **WHEN** a user requests a reset for an email with no account
- **THEN** the confirmation message is indistinguishable from a known email

### Requirement: Passkey and linked identity settings
The account security settings SHALL let a user register and remove passkeys and link or unlink an external identity provider account, refusing to remove the last authentication method when no password fallback exists.

#### Scenario: Register passkey
- **WHEN** an authenticated user registers a passkey from account settings
- **THEN** the passkey appears and can be used to sign in

#### Scenario: Remove last method refused
- **WHEN** a user with no password tries to remove their only passkey or linked identity
- **THEN** the interface reports the refusal from the API

### Requirement: Account settings shell
The authenticated interface SHALL provide a settings area with account, security, appearance, and organizations sections reachable from the topbar account menu and the settings navigation links, and an account profile card for display name and avatar.

#### Scenario: Navigate account settings
- **WHEN** the user opens account settings from the topbar account menu
- **THEN** the settings sections are reachable as navigation links

#### Scenario: Profile update saved
- **WHEN** the user saves a new display name
- **THEN** the change persists and shows after reload

### Requirement: Device session management view
The account settings SHALL list the user's active device sessions with device and address information and SHALL let the user revoke a session or all other sessions.

#### Scenario: Revoke another session
- **WHEN** the user revokes another listed session
- **THEN** that session disappears and its client is no longer authenticated

### Requirement: Unauthenticated access redirects
Opening an authenticated route without a session SHALL redirect to the sign-in view and return the user to the originally requested route after sign-in. A non-admin opening an admin route SHALL be kept out.

#### Scenario: Redirect preserves destination
- **WHEN** an unauthenticated visitor opens a protected route and then signs in
- **THEN** the interface lands on the originally requested route

#### Scenario: Non-admin blocked from admin route
- **WHEN** a non-admin navigates to an admin route
- **THEN** the interface keeps them out
