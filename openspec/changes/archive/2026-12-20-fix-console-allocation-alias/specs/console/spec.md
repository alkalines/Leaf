## ADDED Requirements

### Requirement: Console page shows the primary allocation alias
The Console page SHALL show the primary allocation's alias followed by the bound address when an alias is set, and the bound address alone when it is not.

#### Scenario: Primary allocation with alias
- **WHEN** the user opens the Console page of a server whose primary allocation has alias `play.example.com`
- **THEN** the Address detail shows `play.example.com (203.0.113.11:25566)`

#### Scenario: Primary allocation without alias
- **WHEN** the user opens the Console page of a server whose primary allocation has no alias
- **THEN** the Address detail shows the bound address
