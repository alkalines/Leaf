# Spec Delta

## ADDED Requirements

### Requirement: Firewalls screen
The administration area SHALL provide a Firewalls screen at `/admin/firewall` in the Infrastructure category, replacing the placeholder. It SHALL list visible nodes with live firewall availability, enabled state, and rule count through the shared `ResourceTable`, open the shared node firewall editor, gate the screen by `firewall list`, hide controls without `firewall update`, show unreachable and unavailable nodes as such, and NOT use page-level tabs.

#### Scenario: Firewalls screen lists nodes
- **WHEN** an administrator holding `firewall list` opens Firewalls
- **THEN** the visible nodes appear in the data grid with firewall availability, enabled state, and rule count

#### Scenario: Node firewall opened from the screen
- **WHEN** an administrator with `firewall update` chooses a node's firewall action
- **THEN** the shared node firewall editor opens for that node and applies changes through the node firewall endpoints

#### Scenario: Read-only caller sees no controls
- **WHEN** an administrator holding `firewall list` without `firewall update` opens Firewalls
- **THEN** the node list appears and rule and enable controls are not rendered

#### Scenario: Placeholder is gone
- **WHEN** an administrator opens `/admin/firewall`
- **THEN** the node firewall screen renders instead of a to-be-constructed empty state

#### Scenario: Screen follows permissions
- **WHEN** a caller lacks `firewall list` and navigates to `/admin/firewall`
- **THEN** the interface keeps them out of the route

#### Scenario: Firewalls has no tabs
- **WHEN** an administrator opens Firewalls and opens a node's firewall
- **THEN** the node list and the firewall editor are reachable without a tab bar
