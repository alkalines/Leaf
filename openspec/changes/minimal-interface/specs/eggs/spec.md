# Spec Delta

## ADDED Requirements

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
