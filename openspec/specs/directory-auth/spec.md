# Directory Auth Specification

## Purpose

LDAP authentication and login throttling on the shared session stack.

## Requirements

### Requirement: LDAP directory settings
An administrator SHALL read and save LDAP settings: whether directory authentication is enabled, the server and port, bind DN and bind password, user search base, and whether TLS is used. Validation SHALL reject an incomplete enabled configuration and unsupported ports. Reads SHALL report whether a bind password is stored without returning the password itself.

#### Scenario: Incomplete configuration rejected
- **WHEN** an administrator enables LDAP without a server, bind DN, or search base
- **THEN** the response is 422 and the previous settings remain

#### Scenario: Bind password is write-only
- **WHEN** an administrator saves a bind password and later reads the settings
- **THEN** the read reports that a password is stored and omits its value

#### Scenario: Non-administrator refused
- **WHEN** a regular user tries to read or change LDAP settings
- **THEN** the response is 403

### Requirement: LDAP login
When directory authentication is enabled, a login SHALL verify the password against the directory before issuing a session. A directory refusal SHALL not create a session.

#### Scenario: Directory credentials accepted
- **WHEN** directory authentication is enabled and a login matches the directory
- **THEN** the session is issued

#### Scenario: Directory credentials refused
- **WHEN** directory authentication is enabled and the password is wrong
- **THEN** the response is 401

### Requirement: Login throttling
An administrator SHALL read and save the login throttle policy with a maximum failed-attempt count and a ban duration in seconds. Repeated failures from the same identity or address SHALL be refused with 429 until the ban window passes, and the refusal SHALL report the retry wait.

#### Scenario: Repeated failures banned
- **WHEN** a login fails more times than the configured maximum
- **THEN** the next attempt returns 429 with a retry detail

#### Scenario: Throttle recovers
- **WHEN** the configured ban window has passed
- **THEN** a valid login succeeds again

#### Scenario: Throttle settings are admin-only
- **WHEN** a regular user tries to change the throttle policy
- **THEN** the response is 403
