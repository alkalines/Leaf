# Spec Delta

## Purpose

Authentication: how accounts register and how a user proves identity to the panel, including the second factor.

## ADDED Requirements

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
