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
