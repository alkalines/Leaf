# Branding Specification

## Purpose

Whitelabel appearance and identity settings: site name, logo, favicon, colors, accent color, default theme, mode enablement, and the attribution footer.

## Requirements

### Requirement: General settings page
An administrator SHALL have a General Settings page where they set the site name, logo, favicon, primary color, accent color, default theme, light and dark enablement, and footer attribution. Settings SHALL persist and apply to every screen including sign-in.

#### Scenario: Site name and logo applied
- **WHEN** an administrator sets a new site name and logo
- **THEN** the panel and sign-in view show them and the browser title reflects the site name

#### Scenario: Invalid logo rejected
- **WHEN** an administrator uploads a logo with an unsupported type or over the size limit
- **THEN** the response is 422 and the previous logo remains

#### Scenario: Settings persist
- **WHEN** an administrator saves settings and reloads
- **THEN** the saved values are shown

### Requirement: Colors and accent
An administrator SHALL set the panel's primary color and accent color using a color picker with a swatch trigger, a hex input, and a popover with an area and channel sliders. The chosen colors SHALL apply to both light and dark palettes and to interactive controls.

#### Scenario: Accent color applied
- **WHEN** an administrator sets an accent color
- **THEN** interactive controls render with the chosen accent in light and dark modes

#### Scenario: Color picker edits and saves a color
- **WHEN** an administrator enters a new primary hex color in the color picker and saves
- **THEN** the saved primary color is the new value

### Requirement: Favicon and naming
An administrator SHALL set the favicon and panel naming (browser title and wordmark). The interface SHALL render the configured favicon and naming on every screen.

#### Scenario: Favicon applied
- **WHEN** an administrator sets a favicon
- **THEN** the browser tab shows the configured favicon

#### Scenario: Naming applied
- **WHEN** an administrator sets the panel name
- **THEN** the wordmark and browser title show the configured name

### Requirement: Powered by footer
The interface SHALL show a "Powered by Alkalines Leaf" attribution linking to the project's GitHub repository, and an administrator SHALL be able to keep or hide it while the attribution remains available in panel metadata.

#### Scenario: Attribution shown
- **WHEN** a user opens the panel
- **THEN** the footer shows "Powered by Alkalines Leaf" linking to the GitHub repository

#### Scenario: Attribution hidden
- **WHEN** an administrator hides the attribution
- **THEN** the footer omits it and the panel metadata still reports the attribution

### Requirement: Public branding
The sign-in view SHALL fetch branding before authentication so the configured name, logo, favicon, colors, and theme default render on the unauthenticated screen.

#### Scenario: Sign-in shows branding
- **WHEN** an unauthenticated visitor opens the sign-in view
- **THEN** the configured branding and theme default render without signing in
