# VPS Tools Specification

## Purpose

Tools that operate inside a server: Docker and Podman management, terminals, file management, SFTP, and application installers.

## Requirements

### Requirement: Docker and Podman manager
A user with permission or an administrator SHALL list a server's Docker or Podman containers and images, run containers from an image, deploy a validated docker-compose project, start, stop, and remove containers, and set restart policies and resource quotas. Container names SHALL be unique per server, port mappings SHALL use ports 1 to 65535, and container CPU and RAM limits SHALL NOT exceed the server's allocation. A compose file without a services section SHALL be rejected.

#### Scenario: Run container
- **WHEN** the owner runs a published image as a container
- **THEN** the container appears in the server's container list and reaches running

#### Scenario: Compose deployment
- **WHEN** the owner submits a valid compose file
- **THEN** the project's containers are created and started

#### Scenario: Invalid compose refused
- **WHEN** a compose file has no services section
- **THEN** the response is 422

#### Scenario: Container quota exceeds server refused
- **WHEN** a container requests more CPU cores or memory than the server is allocated
- **THEN** the response is 422

#### Scenario: Duplicate host port refused
- **WHEN** a container maps a host port already used by another container on the server
- **THEN** the response is 409

### Requirement: Web terminal
A user with permission or an administrator SHALL open an interactive web terminal into a server through the panel, with the session authorized as the requesting user and recorded. A Podman terminal SHALL be available only for Podman containers.

#### Scenario: Terminal session opens
- **WHEN** the owner opens a web terminal on a running server
- **THEN** a shell session opens and commands reach the server

#### Scenario: Podman terminal on non-Podman container refused
- **WHEN** the owner opens a Podman terminal for a server without Podman
- **THEN** the response is 422

### Requirement: File manager and SFTP
A user with permission SHALL browse a server's filesystem, upload, download, rename, delete, and change permissions of files and directories through the panel, and SHALL connect over SFTP with credentials generated for the server. SFTP sessions SHALL authenticate against the panel.

#### Scenario: Browse files
- **WHEN** the owner opens the file manager
- **THEN** the server's directories and files appear with sizes and permissions

#### Scenario: Upload file
- **WHEN** the owner uploads a file
- **THEN** it appears at the chosen path with the uploaded content

#### Scenario: SFTP login with generated credentials
- **WHEN** the owner connects over SFTP with the generated credentials
- **THEN** the session opens rooted at the server's files

### Requirement: Control panel and application installers
A user with permission or an administrator SHALL install a supported control panel (cPanel, Plesk, CWP, InterWorx, ISPConfig, Webmin, VestaCP) or a one-click application on a server from the supported OS list. Installation SHALL run as a task and report progress and completion. Installation SHALL refuse an OS outside the panel's supported list.

#### Scenario: Install panel
- **WHEN** the owner installs a supported panel on a compatible server
- **THEN** the install task runs and completes with the panel's access details

#### Scenario: Unsupported OS refused
- **WHEN** a panel is installed on a server with an unsupported OS
- **THEN** the response is 422

#### Scenario: One-click application
- **WHEN** the owner installs a one-click application
- **THEN** the application is installed and its details are reported
