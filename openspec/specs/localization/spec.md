# localization Specification

## Purpose

Translating the panel interface into multiple languages, with a per-user language choice.

## Requirements

### Requirement: Language catalogs
The panel SHALL load its interface strings from per-language catalogs, with English as the complete source catalog. A locale code SHALL be accepted only when it matches the allowed pattern and a catalog exists for it.

#### Scenario: Known locale accepted
- **WHEN** a user selects Portuguese
- **THEN** the interface strings come from the Portuguese catalog

#### Scenario: Unknown locale rejected
- **WHEN** a locale with no catalog is selected
- **THEN** the choice is rejected and the previous locale remains

#### Scenario: Missing translation falls back
- **WHEN** a key is missing from a non-English catalog
- **THEN** the English string is shown

### Requirement: Per-user language
Each user SHALL have a language preference. Requests authenticated as that user SHALL render in their language; unauthenticated pages SHALL use the installation default.

#### Scenario: User language applied
- **WHEN** a user whose language is Portuguese logs in
- **THEN** the interface renders in Portuguese

#### Scenario: Default for anonymous
- **WHEN** an anonymous visitor opens the login page
- **THEN** the installation default language is used

### Requirement: Plugin language packs
A language pack provided by a plugin SHALL become available as a selectable language and SHALL merge its keys with the core catalog, with core keys taking precedence for the same key.

#### Scenario: Plugin language listed
- **WHEN** an enabled plugin provides a language catalog
- **THEN** that language appears in the language selector

#### Scenario: Core key wins
- **WHEN** a plugin catalog redefines a core key
- **THEN** the core string is shown
