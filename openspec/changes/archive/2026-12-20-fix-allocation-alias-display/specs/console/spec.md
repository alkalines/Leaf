## MODIFIED Requirements

### Requirement: Console page shows the primary allocation alias
The Console page SHALL show the primary allocation's alias as the address host with the port when an alias is set, and the resolved bound address alone when it is not.

#### Scenario: Primary allocation with alias
- **WHEN** the user opens the Console page of a server whose primary allocation has alias `play.example.com` on port `25566`
- **THEN** the Address detail shows `play.example.com:25566`

#### Scenario: Primary allocation without alias
- **WHEN** the user opens the Console page of a server whose primary allocation has no alias
- **THEN** the Address detail shows the resolved bound address
