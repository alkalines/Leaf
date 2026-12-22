## ADDED Requirements

### Requirement: Narrow sidebar navigation
On narrow screens the sidebar navigation SHALL stay one row that scrolls sideways, and an open category SHALL show its links in that row after its button.

#### Scenario: Open category keeps the navigation one row
- **WHEN** an administrator opens the Settings category on a 390px wide screen
- **THEN** its links appear in the same row as the category buttons, and the navigation is no taller than one row of links

#### Scenario: Closed category leaves no gap
- **WHEN** an administrator closes an open category on a 390px wide screen
- **THEN** its links are not shown and take no space in the row
