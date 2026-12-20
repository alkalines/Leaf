## ADDED Requirements

### Requirement: Server allocation alias editing
A caller with allocation update access SHALL be able to set or clear an allocation's alias from the server Network page, and the server pages SHALL show the alias with the resolved address when one is set.

#### Scenario: Alias set from the server Network page
- **WHEN** the owner edits an allocation alias to `play.example.com`
- **THEN** the allocation view stores `play.example.com` and the server Network page shows `play.example.com (203.0.113.10:25565)`

#### Scenario: Blank alias clears the alias
- **WHEN** the owner submits a blank alias for an allocation that has one
- **THEN** the stored alias is cleared and the server pages show the resolved address alone
