## ADDED Requirements

### Requirement: Node storage path and data roots on the admin node screen

The admin node detail screen SHALL show the node's storage path and a data roots table listing each root's name, purpose, path, and observed health, using the shared settings rows and resource table. The node edit sheet SHALL carry a storage path field with the node's current value, and saving SHALL send the node update and report the push and apply status. A caller without node update permission SHALL see the storage path read-only and no edit control.

#### Scenario: Node detail lists the data roots

- **WHEN** an administrator opens a node's detail screen
- **THEN** the storage path and every data root with its purpose, path, and observed health appear

#### Scenario: Storage path edited from the node sheet

- **WHEN** an administrator changes the storage path in the node edit sheet and saves
- **THEN** the interface sends the node update and shows the push or apply result

#### Scenario: Storage path is read-only without permission

- **WHEN** a caller with node view but without node update opens the node detail screen
- **THEN** the storage path appears without an edit control
