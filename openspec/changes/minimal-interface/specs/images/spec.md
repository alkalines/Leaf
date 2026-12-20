# Spec Delta

## MODIFIED Requirements

### Requirement: Distributions
An administrator SHALL manage distributions (name, short name, description, logo, screenshot) and associate templates with them. The distribution artwork SHALL be used automatically for its templates in the Operating Systems grid, with a generic fallback when absent. A distribution referenced by a template SHALL NOT be deleted.

#### Scenario: Distribution added
- **WHEN** an administrator adds a distribution
- **THEN** it appears in the distribution list and can be selected for templates

#### Scenario: Distribution in use protected
- **WHEN** an administrator deletes a distribution used by a template
- **THEN** the response is 409

#### Scenario: Distribution artwork is used automatically
- **WHEN** an operating system template belongs to a distribution with artwork
- **THEN** the Operating Systems grid shows that artwork for the template

#### Scenario: Generic artwork is the fallback
- **WHEN** an operating system template has no distribution artwork
- **THEN** the Operating Systems grid shows the generic operating-system image

## ADDED Requirements

### Requirement: Template virtualization kind
Every template SHALL record its virtualization kind, `vm` or `container`, defaulting to `vm` for stored templates without one. Adding a template SHALL require a known kind and reject a missing or unknown kind with 422. The template view SHALL expose the kind and the list SHALL accept a `kind` filter.

#### Scenario: Missing or unknown kind rejected
- **WHEN** an administrator adds a template without a kind or with an unknown kind
- **THEN** the response is 422

#### Scenario: Template list filters by kind
- **WHEN** a caller lists templates with `kind=container`
- **THEN** only container templates are returned and each template carries its kind
