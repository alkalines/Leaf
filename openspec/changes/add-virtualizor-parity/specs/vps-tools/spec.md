# Spec Delta

## Purpose

Tools that operate inside a server: Docker and Podman management, terminals, file management, SFTP, and application installers.

## ADDED Requirements

### Requirement: Docker and Podman manager
A user with permission or an administrator SHALL list a server's Docker or Podman containers and images, run containers from an image (including private registries), deploy a docker-compose project validated before deployment, start, stop, and remove containers, and set container restart policies and resource quotas.

#### Scenario: Run container
- **WHEN** the owner runs a published image as a container
- **THEN** the container appears in the server's container list and reaches running

#### Scenario: Compose deployment
- **WHEN** the owner submits a valid compose file
- **THEN** the project's containers are created and started

#### Scenario: Invalid compose refused
- **WHEN** a compose file has no services section
- **THEN** the response is 422

### Requirement: Web terminal
A user with permission or an administrator SHALL open an interactive web terminal into a server through the panel, with the session authorized as the requesting user and recorded.

#### Scenario: Terminal session opens
- **WHEN** the owner opens a web terminal on a running server
- **THEN** a shell session opens and commands reach the server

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
A user with permission or an administrator SHALL install a supported control panel (cPanel, Plesk, CWP, InterWorx, ISPConfig, Webmin, VestaCP) or a one-click application on a server from the supported OS list. Installation SHALL run as a task and report progress and completion.

#### Scenario: Install panel
- **WHEN** the owner installs a supported panel on a compatible server
- **THEN** the install task runs and completes with the panel's access details

#### Scenario: Unsupported OS refused
- **WHEN** a panel is installed on a server with an unsupported OS
- **THEN** the response is 422

#### Scenario: One-click application
- **WHEN** the owner installs a one-click application
- **THEN** the application is installed and its details are reported
