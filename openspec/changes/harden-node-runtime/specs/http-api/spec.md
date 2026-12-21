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

### Requirement: VNC session responses hide the node endpoint

A VNC session response SHALL return a session handle and capability and SHALL NOT expose the node's host, port, websocket path, or node-side password.

#### Scenario: VNC session response omits node endpoint

- **WHEN** a client opens a VNC session
- **THEN** the response contains a session handle and expiry and no node host or port

#### Scenario: Expired session handle refused

- **WHEN** a client uses an expired or revoked VNC session handle
- **THEN** the panel refuses the connection
