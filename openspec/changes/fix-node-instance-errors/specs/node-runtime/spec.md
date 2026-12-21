## ADDED Requirements

### Requirement: Agent reaches the Wings fork on its API port

The node agent SHALL default its Wings API endpoint to `http://127.0.0.1:8082`, the port the node runtime configures Wings to listen on, and the node compose service SHALL set that endpoint explicitly. Game server provisioning, power, and file calls SHALL reach the Wings fork instead of the panel API.

#### Scenario: Game server provisioning reaches Wings

- **WHEN** the node agent provisions a game server with its default configuration
- **THEN** it sends the Wings API calls to `127.0.0.1:8082` and the panel API does not receive them

#### Scenario: Default endpoint matches the node runtime

- **WHEN** the agent loads its default configuration
- **THEN** `wings_url` is `http://127.0.0.1:8082` and differs from `panel_url`

### Requirement: Wings bind source paths share their host paths

The node container SHALL mount the host `/var/lib/pelican`, `/etc/pelican`, and `/tmp/pelican` directories at the same absolute paths inside the container, so the host Docker daemon resolves every bind mount Wings creates: server data directories, generated `passwd`/`group` and machine-id files, and install script directories.

#### Scenario: Game server container mount sources exist

- **WHEN** Wings creates the Docker container for a game server
- **THEN** the bind sources `/var/lib/pelican/volumes/<uuid>`, `/etc/pelican/passwd`, `/etc/pelican/group`, and `/etc/pelican/machine-id/<uuid>` exist on the host and the container is created

#### Scenario: Installer container script mount exists

- **WHEN** Wings runs a game server's install script
- **THEN** the bind source `/tmp/pelican/<uuid>` exists on the host and the installer container is created

#### Scenario: Wings paths match on both sides

- **WHEN** the node container runs
- **THEN** `/var/lib/pelican`, `/etc/pelican`, and `/tmp/pelican` inside the container are the host directories of the same names

### Requirement: Install containers use an IPv4 user-defined bridge

The node SHALL run Wings install containers on a dedicated IPv4-only user-defined bridge named `leaf-install`, and `just node-up` SHALL create that bridge before starting the node container so Wings does not create it with a conflicting bridge name.

#### Scenario: Install container has working IPv4 egress

- **WHEN** Wings starts a game server's install container
- **THEN** the container joins the IPv4-only `leaf-install` bridge and its downloads do not wait on an unreachable IPv6 route or fail on Docker's default bridge

#### Scenario: Node bring-up creates the install bridge

- **WHEN** `just node-up` runs and the `leaf-install` network is missing
- **THEN** the recipe creates the IPv4-only bridge before starting the node container

### Requirement: Node start rewrites the generated Wings config

The node entrypoint SHALL rewrite `/etc/pelican/config.yml` on every start so generated configuration changes apply to an existing host `/etc/pelican` directory.

#### Scenario: Node start applies the generated config

- **WHEN** the node container starts with an existing `/etc/pelican/config.yml`
- **THEN** the entrypoint writes the configuration from the node image again

### Requirement: Dev allocations bind a host address

The real-node dev seed SHALL allocate the node's ports on the host's IPv4 address, overridable with `LEAF_NODE_IP`, rather than a fixed address that is not assigned to the host.

#### Scenario: Dev allocations bind a host address

- **WHEN** `just dev-real` seeds the real node's allocations
- **THEN** the allocations use the host's IPv4 address so Wings can bind the game server's host port
