# eggs Specification

## Purpose

Reusable game server templates that define images, startup commands, install scripts, configuration files, and validated variables.

## Requirements

### Requirement: Egg definition
An administrator SHALL create, view, update, and delete eggs, each carrying a name, identifier, author, description, icon, Docker images (at least one), startup commands (at least one, distinct), install script container, entry point, privileged-script flag, and script, configuration files, startup detection, stop command, log configuration, features, a file denylist, a force-outgoing-IP flag, an update URL, and tags. An egg with servers using it or with child eggs SHALL NOT be deleted.

#### Scenario: Egg created
- **WHEN** an administrator creates an egg with an image and a startup command
- **THEN** the egg is stored with its images and startup commands

#### Scenario: Empty images rejected
- **WHEN** an administrator creates an egg with no Docker image
- **THEN** the response is 422

#### Scenario: Deletion blocked by servers
- **WHEN** an administrator deletes an egg a server uses
- **THEN** the request fails with 409

#### Scenario: Deletion blocked by children
- **WHEN** an administrator deletes an egg another egg inherits from
- **THEN** the request fails with 409

#### Scenario: Parent configuration inherited
- **WHEN** an egg declares a parent egg
- **THEN** configuration and script fields the egg leaves unset come from the parent

### Requirement: Egg variables
An egg SHALL define variables with a name, description, environment name, default value, validation rules, sort order, and user-viewable and user-editable flags. Environment names SHALL be alphanumeric with dashes or underscores and SHALL NOT use reserved names such as server address, port, memory, UUID, or startup. A required rule SHALL mark the variable required.

#### Scenario: Variable created
- **WHEN** an administrator adds a variable `JAVA_VERSION` with default `21`
- **THEN** the variable appears with its default and rules

#### Scenario: Reserved environment name rejected
- **WHEN** an administrator uses `SERVER_PORT` as an environment name
- **THEN** the response is 422

### Requirement: Egg configuration files and process configuration
An egg SHALL declare configuration files, startup detection, a stop command, and log configuration, and the panel SHALL include them in the server configuration sent to the node. Each configuration file names a path, a parser, and find keys mapped to variable values with optional conditional replacement; a malformed entry is skipped. The stop command is a console command or, prefixed with `^`, a kill signal. Placeholders resolve to server values, memory, and the primary allocation.

#### Scenario: Config file resolves variable
- **WHEN** an egg configuration file maps a find key to a variable and the server has a value for it
- **THEN** the server configuration sent to the node contains the file, its parser, and the replacement with the server's value

#### Scenario: Conditional replacement
- **WHEN** a find key maps different replacements for different values and the variable matches one
- **THEN** only the matching replacement is included

#### Scenario: Malformed config entry skipped
- **WHEN** an egg configuration file entry has no find keys
- **THEN** the entry is skipped and the rest of the configuration is sent

#### Scenario: Stop signal
- **WHEN** an egg's stop command starts with `^`
- **THEN** the node receives a kill signal with that value instead of a console command

#### Scenario: Startup detection lines
- **WHEN** an egg declares startup detection lines
- **THEN** the node receives those lines and the ANSI stripping setting

### Requirement: Egg import and export
An administrator SHALL export an egg as a YAML or JSON document and import an egg from a document or URL. Import SHALL validate the document, rename reserved environment names and rewrite matching startup placeholders, and reject malformed documents. The panel SHALL check configured eggs for updates from their update URL and cache the available version.

#### Scenario: Export then import
- **WHEN** an administrator exports an egg and imports the document as a new egg
- **THEN** the new egg carries the same images, startup commands, and variables

#### Scenario: Reserved name rewritten on import
- **WHEN** an imported document uses a reserved environment name
- **THEN** the imported variable is renamed with a safe prefix and the startup command references the new name

#### Scenario: Malformed document rejected
- **WHEN** an administrator imports an invalid document
- **THEN** the response is 422 and no egg is created

#### Scenario: YAML export
- **WHEN** an administrator exports an egg as YAML
- **THEN** the downloaded document parses as YAML and imports back to the same egg

#### Scenario: Update available reported
- **WHEN** an egg's update URL advertises a newer version
- **THEN** the egg reports an update available

#### Scenario: No update available
- **WHEN** the advertised version is not newer
- **THEN** the egg reports no update

### Requirement: Egg catalog and URL install
The panel SHALL refresh an egg catalog from a configured index, search it, and import an egg from a catalog entry or a URL. An imported egg SHALL be validated like a document import.

#### Scenario: Catalog entry imported
- **WHEN** an administrator imports an egg from the catalog
- **THEN** the egg is stored with the catalog's definition

#### Scenario: URL import
- **WHEN** an administrator imports an egg from a URL
- **THEN** the downloaded document is validated and stored

#### Scenario: Catalog unreachable
- **WHEN** the catalog cannot be reached
- **THEN** the request reports the failure and existing eggs are unchanged

### Requirement: Egg features
An egg SHALL declare supported features, and the panel SHALL apply each feature's validation and behavior for servers using the egg, including process limits, Steam disk space, Java version, Minecraft EULA, and GSL token where declared. An extension may register another feature rule.

#### Scenario: Feature behavior applied
- **WHEN** a server uses an egg declaring a supported feature
- **THEN** the feature's rules apply to that server

#### Scenario: Undeclared feature not applied
- **WHEN** a feature is not declared by the egg
- **THEN** its rules do not apply

### Requirement: Server startup and variables
A server SHALL select an egg, a Docker image from the egg's images, a startup command, and values for the egg's variables. Startup reads SHALL show only user-viewable variables; startup edits SHALL accept only user-editable variables validated by their rules; image changes SHALL accept only the egg's images. The resolved startup command SHALL substitute server values and hide variables the caller cannot view.

#### Scenario: Update variable
- **WHEN** the owner changes a user-editable variable to a valid value
- **THEN** the value is stored and the resolved startup reflects it

#### Scenario: Read-only variable refused
- **WHEN** the owner tries to change a variable marked not user-editable
- **THEN** the response is 400

#### Scenario: Startup read shows allowed images
- **WHEN** the owner reads startup settings
- **THEN** the response lists the egg's images and the resolved startup command

#### Scenario: Image outside egg refused
- **WHEN** the owner selects an image not in the egg's images
- **THEN** the response is 422

#### Scenario: Validation rules applied
- **WHEN** a variable's rules require a number and the owner sends text
- **THEN** the response is 422

#### Scenario: Blank value stored empty
- **WHEN** the owner submits an empty value for a user-editable variable
- **THEN** the value is stored as empty

#### Scenario: Memory and port substituted
- **WHEN** the startup command references memory and port
- **THEN** the resolved command contains the server's memory and primary port and any non-viewable variable appears as hidden

### Requirement: Egg change and startup events
An administrator SHALL change a server's egg, resetting image and startup to the new egg's defaults and optionally preserving variable values by environment name. Editing startup variables, the startup command, or the image SHALL record activity events.

#### Scenario: Egg change resets defaults
- **WHEN** an administrator changes a server to another egg
- **THEN** the server uses the new egg's first image and first startup command

#### Scenario: Preserve variables by name
- **WHEN** an administrator changes the egg preserving variables
- **THEN** values with matching environment names carry over

#### Scenario: Startup edit logged
- **WHEN** the owner changes a startup variable
- **THEN** a startup edit activity record exists

### Requirement: Pelican egg import
Importing an egg document SHALL accept Pelican egg JSON or YAML (`PLCN_v1` to `PLCN_v3`, `PTDL_v1` to `PTDL_v2`) as well as Leaf documents. An unrecognized `meta.version` or malformed document SHALL be rejected with 422 and create no egg.

#### Scenario: Pelican egg imported from a document
- **WHEN** an administrator imports a Pelican egg JSON or YAML document
- **THEN** the egg carries its images, startup command, install script, config files, startup detection, log configuration, stop command, update URL, and variables with split rules

#### Scenario: Pelican egg imported from a URL or catalog
- **WHEN** an administrator imports an egg from a URL or catalog entry that serves a Pelican egg document
- **THEN** the egg is validated and stored like a document import

#### Scenario: Unrecognized Pelican version rejected
- **WHEN** a Pelican document names an unknown `meta.version`
- **THEN** the response is 422 and no egg is created

### Requirement: Pelican egg field mapping
A Pelican egg SHALL map `meta.update_url`, `docker_images`, `startup` or `startup_commands`, `config.files`, `config.startup`, `config.logs`, `config.stop`, `scripts.installation`, `features`, `file_denylist`, `tags`, and `variables` onto the egg. Pipe-separated rules SHALL be split, reserved environment names rewritten, and base64 icon data dropped.

#### Scenario: Pelican reserved variable rewritten
- **WHEN** a Pelican egg declares a reserved environment name such as `SERVER_PORT`
- **THEN** the imported variable is renamed with the safe prefix and the startup command references the new name

### Requirement: Pelican catalog index
The catalog SHALL default to the Pelican egg index. Parsing a Pelican index SHALL map every nest egg to an entry whose identifier is the slug of the egg name, whose version is `meta.version`, whose URL is `download_url`, and whose tags carry the nest name; repeated names SHALL receive a numeric suffix.

#### Scenario: Default catalog is the Pelican index
- **WHEN** no repository was set and an administrator refreshes the catalog
- **THEN** the catalog lists the eggs of the Pelican index and the effective repository URL is the Pelican index

#### Scenario: Pelican index nests parse into entries
- **WHEN** the index has a nest with two eggs sharing a name
- **THEN** entries carry slug identifiers, versions, download URLs, and the nest tag, and the second name receives a suffix

### Requirement: Pelican egg image order and EULA acceptance
A Pelican egg document SHALL keep the declared order of its `docker_images`, so the first image stays the default. A game server whose egg declares the `eula` feature SHALL receive `eula.txt` with `eula=true` in its server directory during installation, so the first start does not exit for lack of EULA acceptance.

#### Scenario: Docker image order preserved
- **WHEN** a Pelican egg document lists Java 25 before Java 11
- **THEN** the imported egg keeps Java 25 as its first image

#### Scenario: EULA feature writes eula.txt
- **WHEN** a game server with an egg declaring the `eula` feature is provisioned
- **THEN** its install script writes `eula=true` into `/mnt/server/eula.txt` before the server starts

### Requirement: Repository egg preference
When a repository offers the same egg as a Pelican document and a Pterodactyl document, discovery SHALL keep the Pelican entry and drop the Pterodactyl duplicate. Eggs offered only as Pterodactyl documents SHALL still be indexed, and same-format name repeats SHALL receive a numeric suffix.

#### Scenario: Pelican egg wins over its Pterodactyl twin
- **WHEN** a repository contains both a Pelican and a Pterodactyl document for the same egg
- **THEN** the catalog lists one entry pointing at the Pelican document

#### Scenario: Pterodactyl-only egg is indexed
- **WHEN** a repository only offers a Pterodactyl document for an egg
- **THEN** that egg becomes a catalog entry

### Requirement: Egg catalog repository
An administrator SHALL set the egg catalog repository URL from the admin panel. The URL SHALL be a Pelican or Leaf index URL, a GitHub organization URL, or a GitHub repository URL. A GitHub source SHALL be crawled through its tree listing and JSON and YAML candidates, and only documents that validate as eggs SHALL be indexed. Setting SHALL replace the cached catalog and remember the URL; failure SHALL leave both unchanged. Refresh SHALL reuse the remembered URL.

#### Scenario: Repository set and refreshed
- **WHEN** an administrator sets the catalog repository to a new index URL
- **THEN** the catalog lists the new index entries and a later refresh fetches from that URL

#### Scenario: GitHub repository crawled
- **WHEN** an administrator sets the repository to a GitHub repository URL
- **THEN** its JSON and YAML candidates are fetched, non-egg documents are skipped, and each egg document becomes an entry pointing at its raw URL

#### Scenario: GitHub organization crawled
- **WHEN** an administrator sets the repository to a GitHub organization URL
- **THEN** each active repository of the organization is crawled for egg documents and the valid eggs become catalog entries

#### Scenario: Repository URL exposed
- **WHEN** an administrator reads the catalog repository
- **THEN** the response carries the effective URL, which is the Pelican index when no repository was set

#### Scenario: Unreachable repository leaves catalog unchanged
- **WHEN** an administrator sets a repository that cannot be fetched
- **THEN** the request reports the failure and the previous catalog and URL remain
