# Spec Delta

## ADDED Requirements

### Requirement: Node configuration file card

The node detail screen SHALL show the generated `config.yml` in a titled **Node configuration file** settings group with a one-sentence description naming where to save it and visible **Copy config** and **Download config** actions. The card SHALL be shown only to callers with `node update` permission.

#### Scenario: Administrator copies the node configuration

- **WHEN** an administrator opens a node's detail screen
- **THEN** the Node configuration file card shows the save-location description and Copy config and Download config buttons

#### Scenario: Copy config copies the generated file

- **WHEN** an administrator clicks Copy config
- **THEN** the generated `config.yml` is written to the clipboard

#### Scenario: Read-only administrator sees no configuration file

- **WHEN** a caller lacks `node update` permission
- **THEN** the generated configuration and its Copy config and Download config actions are not rendered
