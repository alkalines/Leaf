# Workloads Specification

## Purpose

VirtAI assistant configuration: the provider credentials and defaults administrators set, and the bring-your-own-key settings end users may override.

## Requirements

### Requirement: VirtAI assistant settings
An administrator SHALL enable or disable VirtAI and configure its AI provider, API key, model name, custom endpoint URL, bot display name, and whether end users may bring their own key. The provider and key SHALL be stored encrypted and the API key SHALL NOT be returned by reads. A saved configuration SHALL be used for assistant requests.

#### Scenario: Enable VirtAI
- **WHEN** an administrator enables VirtAI with a provider, API key, and model
- **THEN** the assistant is enabled with those settings

#### Scenario: API key hidden on read
- **WHEN** the VirtAI settings are read after saving an API key
- **THEN** the response omits the API key

#### Scenario: Missing provider rejected
- **WHEN** an administrator enables VirtAI without selecting a provider
- **THEN** the response is 422

#### Scenario: End-user bring-your-own-key toggle
- **WHEN** an administrator enables BYOK for end users
- **THEN** end users can configure their own provider, model, endpoint, and key

#### Scenario: BYOK disabled refuses user key
- **WHEN** an end user submits their own key while BYOK is disabled
- **THEN** the request is refused with 403

### Requirement: Per-user VirtAI overrides
When bring-your-own-key is allowed, a user SHALL store their own provider, API key, model, and endpoint. A user without an override SHALL inherit the administrator's settings. A user's API key SHALL NOT be returned by reads and SHALL NOT be visible to other users.

#### Scenario: User override stored
- **WHEN** a user saves their own provider key while BYOK is allowed
- **THEN** assistant requests for that user use the user's settings

#### Scenario: User inherits administrator settings
- **WHEN** a user without an override sends an assistant request
- **THEN** the request uses the administrator's configured settings

#### Scenario: Other users cannot read a key
- **WHEN** one user reads VirtAI settings belonging to another user
- **THEN** the request is refused or the other user's key is omitted
