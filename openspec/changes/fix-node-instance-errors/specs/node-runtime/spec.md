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
