# Themes Specification

## Purpose

Light, dark, and system appearance modes with a persisted per-user preference, an installation default, and an optional forced theme.

## Requirements

### Requirement: Appearance mode switching
The interface SHALL support light, dark, and system appearance modes, applied by toggling the root theme class. A user SHALL switch modes from the topbar account menu and the account appearance settings.

#### Scenario: Switch to dark
- **WHEN** the user selects dark mode
- **THEN** the interface renders in the dark palette

#### Scenario: System mode follows preference
- **WHEN** the user selects system mode and the operating system prefers dark
- **THEN** the interface renders in the dark palette

#### Scenario: No flash of wrong theme
- **WHEN** the page loads for a user with a saved dark preference
- **THEN** the dark palette applies without first rendering the light palette

### Requirement: Persisted user preference
A user's appearance choice SHALL persist across sessions. A signed-out visitor's choice SHALL persist on the device.

#### Scenario: Preference survives reload
- **WHEN** a user selects dark mode and reloads the panel
- **THEN** the interface renders dark

#### Scenario: Anonymous preference persists
- **WHEN** a signed-out visitor selects dark mode on the sign-in view and returns
- **THEN** the sign-in view renders dark

### Requirement: Installation default and forced theme
An administrator SHALL set the installation default appearance mode. An administrator SHALL optionally force a mode for all users, which overrides user choices; when not forced, a user's own choice takes precedence over the default.

#### Scenario: Default applied
- **WHEN** a user with no saved choice opens the panel
- **THEN** the installation default mode is applied

#### Scenario: Forced mode wins
- **WHEN** an administrator forces dark mode and a user selects light
- **THEN** the interface renders dark

#### Scenario: User choice overrides default
- **WHEN** no mode is forced and a user with a saved choice opens the panel
- **THEN** the user's choice is applied instead of the default

### Requirement: Light and dark availability
An administrator SHALL enable or disable light and dark modes. A disabled mode SHALL NOT be offered or applied, falling back to an enabled mode.

#### Scenario: Dark disabled
- **WHEN** an administrator disables dark mode
- **THEN** dark mode is not offered and the interface renders in an enabled mode even if the user previously chose dark
