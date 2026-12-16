# Spec Delta

## Purpose

The panel's visible identity: branding, themes, and languages.

## ADDED Requirements

### Requirement: Whitelabel branding
An administrator SHALL set the panel's site name, logo, login screen logo, favicon, and footer copyright. The interface SHALL render with the configured branding on every screen including login. An uploaded logo SHALL be a png, jpg, or svg image no larger than 300 KB.

#### Scenario: Branding applied
- **WHEN** an administrator sets a new site name and logo
- **THEN** the panel and login screen show them

#### Scenario: Invalid logo rejected
- **WHEN** an administrator uploads a logo with an unsupported extension or over 300 KB
- **THEN** the response is 422

### Requirement: Themes and per-user customization
An administrator SHALL select the default theme, and a user SHALL choose their own theme and dark mode where available. The user's choice SHALL persist across sessions.

#### Scenario: Default theme set
- **WHEN** an administrator sets the default theme
- **THEN** users without a choice see it

#### Scenario: User theme persists
- **WHEN** a user picks dark mode
- **THEN** their following sessions render dark

### Requirement: Languages
The panel SHALL ship language catalogs and an administrator SHALL manage them. A user SHALL select their language and the interface SHALL render in it where a catalog exists, falling back to the default language otherwise. Strings without a translation SHALL render in the default language.

#### Scenario: Language selected
- **WHEN** a user selects a language with a catalog
- **THEN** the interface renders in it

#### Scenario: Missing catalog falls back
- **WHEN** a user selects a language without a complete catalog
- **THEN** untranslated strings render in the default language
