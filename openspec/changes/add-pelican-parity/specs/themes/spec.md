# Spec Delta

## Purpose

Interface themes and per-user display preferences that change how the panel looks without changing its behavior.

## ADDED Requirements

### Requirement: Theme selection
The panel SHALL support a default theme and themes registered by plugins. An administrator SHALL set the default theme and optionally force it for all users. A forced theme SHALL override user choices; an unregistered or unavailable theme SHALL fall back to the default.

#### Scenario: Default theme applied
- **WHEN** a user with no theme preference opens the panel
- **THEN** the default theme is applied

#### Scenario: Forced theme wins
- **WHEN** an administrator forces a theme and a user selects another
- **THEN** the forced theme is shown

#### Scenario: Missing theme falls back
- **WHEN** a user's selected theme is no longer registered
- **THEN** the default theme is shown

### Requirement: Per-user customization
Each user SHALL store display preferences including console row count, console font and font size, graph period, navigation layout, dashboard layout, theme, button style, redirect-to-admin preference, and servers per page. Invalid values SHALL be rejected or replaced with defaults.

#### Scenario: Console size saved
- **WHEN** a user sets console rows to 40
- **THEN** the console opens with 40 rows on the next visit

#### Scenario: Invalid preference rejected
- **WHEN** a user submits a non-numeric console row count
- **THEN** the value is rejected and the default remains

### Requirement: Render hooks
The panel SHALL expose named render positions that extensions can contribute content to, including header areas, page tabs, step positions, and footer start and end positions.

#### Scenario: Extension contributes to footer
- **WHEN** an extension registers content for the footer end position
- **THEN** that content renders at the footer end
