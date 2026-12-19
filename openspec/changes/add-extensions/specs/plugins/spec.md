# Spec Delta

## Purpose

Adds the runtime contracts for extension lifecycle hooks and secret extension settings to the `plugins` capability. The administrative surface for these behaviors is owned by the `extensions` capability.

## ADDED Requirements

### Requirement: Extension lifecycle hooks

The panel SHALL provide a closed catalog of hook points, each an action or filter, and SHALL allow administrators to register an extension at a hook point with a priority and to unregister it. Registrations at a hook point SHALL run in ascending priority order. A registration SHALL NOT run when its extension is disabled, failed, or uninstalled, or while safe mode is enabled. Registering an unknown hook point, a blank extension name, or a duplicate point and extension SHALL be rejected with 422.

#### Scenario: Hooks run in priority order

- **WHEN** two enabled extensions are registered at the same hook point with priorities 10 and 20
- **THEN** the priority 10 registration runs before the priority 20 registration

#### Scenario: Unknown hook point rejected

- **WHEN** a registration names a hook point outside the catalog
- **THEN** the request is rejected with 422 and no registration is stored

#### Scenario: Duplicate registration rejected

- **WHEN** an extension is already registered at a hook point and the same point and extension are registered again
- **THEN** the request is rejected with 422 and the existing registration stays unchanged

#### Scenario: Disabled extension hook skipped

- **WHEN** a registered extension is disabled or uninstalled, or safe mode is enabled
- **THEN** the registration does not run at the hook point

### Requirement: Extension secret settings

An extension manifest setting field SHALL support an optional `secret` flag defaulting to `false`. Secret fields SHALL be write-only through the extension settings API and form: reads report whether a value is set, blank or omitted preserves it, a new value replaces it, and an explicit clear removes it. Stored secrets SHALL reach only the sandbox environment and never responses, audit entries, or logs.

#### Scenario: Secret field write-only read

- **WHEN** a secret setting has a stored value and an administrator reads the settings form
- **THEN** the response reports that the value is set and omits the value

#### Scenario: Blank secret preserves stored value

- **WHEN** a settings save omits a secret field or leaves it blank
- **THEN** the previously stored secret remains in use

#### Scenario: New secret replaces stored value

- **WHEN** a settings save provides a new value for a secret field
- **THEN** the new value replaces the stored secret and is passed to the sandbox on the next start

#### Scenario: Secret never logged or audited

- **WHEN** a secret setting is saved and audited
- **THEN** the response, audit entry, and application logs do not contain the secret value

#### Scenario: Manifest without secret flag loads unchanged

- **WHEN** an installed extension manifest declares settings without the `secret` flag
- **THEN** the manifest loads and its settings remain readable as before
