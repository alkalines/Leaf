# Spec Delta

## ADDED Requirements

### Requirement: Instance firewall protocol

The `agent.v1.NodeAgent` service SHALL carry instance firewall operations over mTLS. `ApplyFirewall` SHALL carry the provider id, kind, public address, and rules; `RemoveFirewall` SHALL enter bypass; `GetInstanceFirewall` SHALL return public and private addresses, enabled state, rules, and mappings. Invalid input SHALL return `INVALID_ARGUMENT`, an unavailable firewall `UNAVAILABLE`, and unsupported operations `UNIMPLEMENTED`.

#### Scenario: Apply firewall with public address

- **WHEN** the panel sends `ApplyFirewall` with a provider id, kind, public address, and rules
- **THEN** the agent applies the rules to the node nftables table and answers success

#### Scenario: Remove firewall enters bypass mode

- **WHEN** the panel sends `RemoveFirewall` for an instance
- **THEN** the agent puts the instance firewall in bypass mode and answers success

#### Scenario: Read firewall state

- **WHEN** the panel sends `GetInstanceFirewall` for an instance
- **THEN** the agent returns its public address, private subnet, private address, enabled state, rules, and active dynamic mappings

#### Scenario: Invalid rules rejected

- **WHEN** the panel sends a rule with an invalid port range or protocol
- **THEN** the agent rejects the request with `INVALID_ARGUMENT` before touching nftables

#### Scenario: Missing nft reported

- **WHEN** the node has no usable `nft`
- **THEN** applying a firewall returns an unavailable status with the reason and leaves the existing firewall state unchanged

### Requirement: Instance deletion protocol

The `agent.v1.NodeAgent` service SHALL delete instances through `DeleteInstance`, resolving the provider from an optional kind (`vm`, `container`, or `game`) and keeping the legacy provider probe when the kind is absent. Deletion SHALL be idempotent: a not-found instance or no claiming provider SHALL answer success, and the instance's firewall state SHALL be removed after success or when already absent.

#### Scenario: Delete with explicit kind

- **WHEN** the panel sends `DeleteInstance` with a provider id and the kind `vm`, `container`, or `game`
- **THEN** the agent resolves the provider for that kind and deletes the instance

#### Scenario: Delete without kind uses the provider probe

- **WHEN** the panel sends `DeleteInstance` with an empty kind
- **THEN** the agent locates the provider by probing registered providers and deletes the instance

#### Scenario: Invalid kind rejected

- **WHEN** the panel sends `DeleteInstance` with a kind other than `vm`, `container`, or `game`
- **THEN** the agent rejects the request with `INVALID_ARGUMENT` before touching any provider

#### Scenario: Already deleted instance succeeds

- **WHEN** the panel sends `DeleteInstance` for an instance the provider reports as not found, or for which no provider claims the instance
- **THEN** the agent answers success instead of an error

#### Scenario: Firewall state cleared on deletion

- **WHEN** the panel sends `DeleteInstance` and the instance is deleted or already absent
- **THEN** the agent removes the instance's firewall state and ignores a firewall removal error

#### Scenario: Provider failure returns mapped error

- **WHEN** the resolved provider fails deletion with a genuine error
- **THEN** the agent returns the mapped error status

### Requirement: OS image catalog protocol

The `agent.v1.NodeAgent` service SHALL expose `ListOsImages` returning the curated operating system images available to the node, aggregating media providers that support OS images. Each entry SHALL carry alias, distribution, release, variant, architecture, VM support, and container support.

#### Scenario: List catalog entries

- **WHEN** the panel sends `ListOsImages` to a node whose media provider supports OS images
- **THEN** the agent returns the catalog entries with alias, distribution, release, variant, architecture, VM flag, and container flag

#### Scenario: No supporting provider

- **WHEN** the panel sends `ListOsImages` to a node with no media provider that supports OS images
- **THEN** the agent returns `UNIMPLEMENTED`

#### Scenario: Catalog fetch failure

- **WHEN** the node cannot fetch or parse the curated catalog
- **THEN** `ListOsImages` returns `UNAVAILABLE` with the reason

### Requirement: Media download source kind

The `DownloadMedia` request SHALL carry a `source_kind` field naming where the source comes from: `url`, `file`, or `incus`. The agent SHALL forward the source kind and source to the media provider so `incus` names an image alias the node pulls through its image source and `url` or `file` names a downloadable location.

#### Scenario: Media download carries source kind

- **WHEN** the panel sends `DownloadMedia` with a name, source, and `source_kind`
- **THEN** the agent forwards the source kind to the media provider and streams progress and completion

#### Scenario: Incus source kind reaches the provider

- **WHEN** the panel sends `DownloadMedia` with `source_kind` `incus` and an image alias
- **THEN** the provider receives the alias with the `incus` source kind
