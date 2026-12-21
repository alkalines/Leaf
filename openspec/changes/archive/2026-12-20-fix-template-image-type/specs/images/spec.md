# Spec Delta

## ADDED Requirements

### Requirement: Downloaded image matches the template kind
A node downloading a template from an Incus image alias SHALL request the image of the template's virtualization kind: a VM template downloads the virtual-machine image and a container template downloads the container image, so an alias published for both kinds stores the image the template promises.

#### Scenario: Shared alias stores the virtual-machine image
- **WHEN** a VM template is downloaded from an Incus alias that publishes both a container and a virtual-machine image
- **THEN** the node stores the virtual-machine image under the template

#### Scenario: Container template stores the container image
- **WHEN** a container template is downloaded from an Incus alias
- **THEN** the node stores the container image under the template
