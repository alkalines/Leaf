# Spec Delta

## MODIFIED Requirements

### Requirement: Signed URL responses

Endpoints that hand off binary transfer SHALL return a signed URL object with the URL and its expiry. The URL SHALL be usable without a session and SHALL expire after its stated lifetime. The panel SHALL mint the URL from a panel-signed asymmetric grant that the node verifies with public verification material, and bytes SHALL travel through the panel tunnel.

#### Scenario: Signed URL returned

- **WHEN** a client requests a file download
- **THEN** the response contains a URL and expiry time

#### Scenario: Signed URL used without session

- **WHEN** the URL is fetched without a session cookie
- **THEN** the transfer succeeds until expiry

#### Scenario: Node verifies with public material

- **WHEN** the node receives the grant behind the signed URL
- **THEN** it verifies the panel signature with public material and no shared secret

## ADDED Requirements

### Requirement: VNC session responses return a scoped capability

A VNC session response SHALL return the node's authenticated VNC endpoint, a short-lived single-use capability, and its expiry, and SHALL NOT expose the node-side VNC password. The node SHALL verify the capability with public material and consult the panel for login and permission checks.

#### Scenario: VNC session response carries endpoint and capability

- **WHEN** a client opens a VNC session
- **THEN** the response contains the node endpoint, a capability, and its expiry, and no node-side password

#### Scenario: Expired or revoked capability refused

- **WHEN** a client uses an expired, replayed, or revoked VNC capability
- **THEN** the node refuses the connection
