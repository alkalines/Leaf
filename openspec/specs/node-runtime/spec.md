# node-runtime Specification

## Purpose

The node environment — Incus, Docker for Wings, the Wings fork, and the real-provider agent — as an operable unit a developer or CI can bring up, use, reset, and tear down from any Linux host or WSL2 guest with nothing but Docker.

## Requirements

### Requirement: Node environment comes up through one command

Bringing the node runtime up SHALL be a single `just node-up` invocation that checks the host Incus and Docker sockets, builds the node image, creates the container, and waits for the real-provider agent to listen on port 7171, without any manual step inside the container. The invocation SHALL be idempotent: running it against an already-initialized node SHALL leave the host Incus instances and the container untouched.

#### Scenario: Fresh host reaches a working node

- **WHEN** `just node-up` runs on a fresh Linux host with Docker access, host Incus configured, and no prior node container
- **THEN** the command completes successfully, the node container is running, and the agent answers on port 7171

#### Scenario: Re-running bring-up is safe

- **WHEN** `just node-up` runs a second time after a successful first run
- **THEN** it completes without recreating the pool, the network, or deleting any existing instance

### Requirement: Node reset returns the environment to a clean state

A `just node-clean` invocation SHALL stop and remove the node container while leaving host Incus instances and state intact, because Incus lives on the host and not in a container volume.

#### Scenario: Reset wipes node state

- **WHEN** `just node-clean` runs while the node container is up
- **THEN** the node container is removed and the host Incus instances remain untouched

### Requirement: Real-provider agent runs in the node container

The real-provider agent SHALL run inside the node container, reach Incus through the mounted socket and Wings on loopback, start only the agent, and start Wings as a supervised child. The agent SHALL read its node configuration from `/etc/leaf/config.yml` or `AGENT_CONFIG_PATH`/`--config`, failing startup with a message naming the path when it is missing.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node container is up with a valid node configuration
- **THEN** the agent serves its control endpoint with the Incus and Wings providers registered, and the panel connects to it over mTLS

#### Scenario: Agent starts Wings

- **WHEN** the node container starts with a valid node configuration
- **THEN** the agent starts the Wings fork against the shim it serves

#### Scenario: Missing node configuration fails clearly

- **WHEN** the agent starts without a node configuration file
- **THEN** it exits with an error naming the expected file path and the panel step that creates it

#### Scenario: Agent and Wings logs reach Docker

- **WHEN** the node container runs and either the agent or Wings writes a log line
- **THEN** the line appears in the node container's Docker log stream without a file redirect

#### Scenario: Stopping the container stops both processes

- **WHEN** the node container receives a stop signal
- **THEN** the agent stops Wings and exits

### Requirement: Node is reachable from the panel and its Incus is reachable from the host

The node container SHALL be reachable from the panel only through the agent's control endpoint over mTLS and from browsers only through the data port with a ticket. It SHALL NOT run Incus, mount the host Incus socket, and keep Wings and the Incus API on loopback. The agent SHALL verify the panel client certificate against the CA pinned in its node configuration.

#### Scenario: Panel reaches the real node

- **WHEN** the panel calls the node's control endpoint
- **THEN** the real-provider agent in the node container answers over mTLS with the certificate issued for the node

#### Scenario: Node rejects a panel with another CA

- **WHEN** a client presents a certificate signed by a CA other than the one in the node configuration
- **THEN** the node refuses the connection

#### Scenario: Node uses the host Incus socket

- **WHEN** the node container is up
- **THEN** the agent lists instances from the host Incus daemon and no Incus daemon runs inside the container

#### Scenario: Node WebUI is reachable from the host

- **WHEN** the host Incus daemon is running
- **THEN** its HTTPS API answers on the host loopback and `just node-webui` configures the host's WebUI remote

#### Scenario: Node internals are not published

- **WHEN** the node container is up
- **THEN** Wings, the host Incus HTTPS API, and the agent's control port are reachable only on the host's loopback, and the agent's data port is the only listener the node publishes

### Requirement: Wings runs against the shim in the container

The agent SHALL start the Wings fork inside the node container as a supervised child against the shim the agent serves, using the Wings binary built into the node image — so no Go toolchain exists at runtime and no hand-written Wings configuration is required.

#### Scenario: Wings boots against the shim

- **WHEN** the node container is up
- **THEN** the agent starts Wings, the fork fetches its server list from the shim, and it reports loading the configuration

### Requirement: Missing capabilities degrade with a clear error

When the host cannot support part of the node runtime — no `/var/lib/incus/unix.socket` for Incus, no `/var/run/docker.sock` for Wings containers, or no KVM for VMs — bring-up SHALL report exactly which capability is missing and what still works, rather than failing mid-way with an opaque daemon error.

#### Scenario: Host without KVM

- **WHEN** the node starts on a host whose KVM is absent
- **THEN** the node reports that virtual machines are unavailable and why, while containers and game servers keep working

#### Scenario: Nested Docker cannot start

- **WHEN** the host Docker socket is missing or unreachable
- **THEN** `just node-up` reports Docker as the missing capability and points at starting Docker on the host

#### Scenario: Missing host sockets

- **WHEN** the host Incus or Docker socket is absent
- **THEN** `just node-up` reports the missing socket and the host setup step instead of starting a half-working node

### Requirement: Per-instance private IPv6 networks

Every instance SHALL own a fixed private IPv6 `/64` derived from its kind and provider id, alongside its private IPv4 `/24`, with gateway `::1` and instance address `::2`. Incus bridges and Wings Docker bridges SHALL be created with that private IPv6 subnet and IPv6 NAT disabled so public IPv6 addresses never appear on instance interfaces.

#### Scenario: Incus bridge carries the private IPv6 subnet
- **WHEN** the agent creates an Incus instance
- **THEN** its per-instance bridge is configured with the derived private IPv6 gateway and `/64`, IPv6 NAT disabled, and a DHCPv6 range pinned to the instance address

#### Scenario: Docker bridge carries the private IPv6 subnet
- **WHEN** the agent creates a game container bridge
- **THEN** Docker creates the bridge with the derived private IPv6 subnet and gateway

#### Scenario: Private IPv6 collides like IPv4
- **WHEN** two instances derive the same private subnet
- **THEN** the node firewall refuses the second registration with a validation error

### Requirement: Per-instance private subnets

Every instance SHALL have a dedicated fixed private IPv4 `/24` derived from its kind and provider id: VMs use `10.100.0.0/16`, Incus containers `10.101.0.0/16`, and game containers `10.102.0.0/16`, with gateway `.1` and instance address `.2`. Public addresses SHALL NOT be configured on an instance interface.

#### Scenario: VM gets its own subnet

- **WHEN** a VM is created on an Incus node
- **THEN** it is attached to a per-instance Incus network whose subnet is derived from the VM provider id and whose gateway is `.1`, and the VM has private address `.2`

#### Scenario: Pelican container gets its own subnet

- **WHEN** a game server container is created by Wings
- **THEN** it runs on a Docker bridge dedicated to that server with the derived fixed subnet, gateway `.1`, and container address `.2`

#### Scenario: Subnet collision is refused

- **WHEN** a second instance derives the same private subnet as an existing instance on the node
- **THEN** registration fails with a validation error naming the colliding instance instead of sharing the subnet

### Requirement: Node firewall runtime

The node runtime SHALL provide the `nft` binary and the capabilities needed to manage the node's nftables instance firewall. When `nft` is missing or cannot be used, the agent SHALL report the instance firewall unavailable with the reason and keep other node operations working.

#### Scenario: Firewall available in the node container

- **WHEN** the node container is up
- **THEN** the agent can apply an nftables table for an instance and read it back

#### Scenario: Missing nft degrades clearly

- **WHEN** the host has no usable `nft`
- **THEN** the agent reports the instance firewall unavailable with the reason and other node operations still work

### Requirement: Incus idempotent instance deletion

Deleting an Incus instance on the node SHALL treat an already-absent instance as deleted and still remove its per-instance network and firewall state. A running instance SHALL be force-stopped before deletion. Genuine Incus transport or refusal errors SHALL still fail.

#### Scenario: Missing instance still removes the network

- **WHEN** the panel deletes an Incus instance whose instance record is already gone from Incus
- **THEN** the node treats the instance as deleted and still removes its per-instance network when present

#### Scenario: Running instance is force-stopped

- **WHEN** the panel deletes a running Incus instance
- **THEN** the node force-stops it before deleting it

#### Scenario: Firewall state cleared

- **WHEN** the panel deletes an Incus instance that has firewall state on the node
- **THEN** the node removes that instance's firewall state even when the instance was already absent

### Requirement: Incus curated OS image catalog

The node SHALL expose the Linux Containers curated OS image catalog filtered to the node architecture, fetching `https://images.linuxcontainers.org/streams/v1/images.json`. Each entry SHALL carry the shortest canonical alias, distribution, release, variant, architecture, and VM and container support; entries SHALL be sorted by distribution, release, variant, and alias and deduplicated by alias.

#### Scenario: Catalog filtered to node architecture

- **WHEN** the node builds the catalog for its Incus-reported architecture
- **THEN** only entries for that architecture appear

#### Scenario: Host architecture fallback

- **WHEN** Incus does not report an architecture
- **THEN** the node filters the catalog to the host architecture

#### Scenario: Canonical alias and support flags

- **WHEN** a catalog product lists several aliases and latest-version image types
- **THEN** the entry carries the shortest trimmed alias and marks VM support when a disk VM image exists and container support when a rootfs or squashfs image exists

#### Scenario: Catalog unavailable

- **WHEN** the node cannot fetch or parse the curated catalog
- **THEN** the catalog request fails as unavailable with the reason

### Requirement: Incus image pulls for local templates

The node SHALL honor the media download `source_kind` (`url`, `file`, or `incus`). For an `all_nodes` Incus-sourced template, the Incus provider SHALL pull the image alias through an Incus image-source request instead of an HTTP download, creating the image under the template name and reporting progress and completion; `dynamic` templates SHALL NOT be downloaded to nodes. `url` and `file` sources SHALL keep the existing download path.

#### Scenario: Incus image alias pulled through the image source

- **WHEN** the panel requests a media download with `source_kind` `incus`, the template name, and an image alias
- **THEN** the Incus provider submits an image-source pull for that alias and reports progress and completion

#### Scenario: URL download keeps working

- **WHEN** the panel requests a media download with `source_kind` `url` and a URL
- **THEN** the node fetches the URL and reports progress and completion

#### Scenario: Dynamic template skips the node download

- **WHEN** an administrator creates a dynamic Incus template
- **THEN** no media download request reaches the node

### Requirement: Incus instances from dynamic templates

The node SHALL create an Incus instance from a dynamic template by resolving the server image `images:<alias>` through the Incus simplestreams image source so Incus pulls the image on demand, without requiring a prior template download on the node. When the image source cannot be reached or the pull fails, instance creation SHALL fail with the Incus error.

#### Scenario: Dynamic template instance pulls from images remote

- **WHEN** the panel asks the node to create an Incus instance with image `images:<alias>`
- **THEN** the Incus create request uses the simplestreams image source for that alias and no local template download is required

#### Scenario: Dynamic pull failure surfaces the node error

- **WHEN** the image source is unreachable or the image pull fails during instance creation
- **THEN** the create fails and the node returns the Incus error

### Requirement: Node agent renders the Wings configuration

The agent SHALL render the Wings configuration from the node configuration the panel pushes — the node's data roots, the loopback API address, the shim as the panel remote, and the node token pair as Wings' `token_id` and `token` — write it where Wings reads it, and restart Wings when the rendered configuration changes. No Wings configuration file SHALL need hand editing on a node.

#### Scenario: Wings configuration written from the node configuration

- **WHEN** the panel pushes a node configuration naming a data root
- **THEN** the agent writes the Wings configuration naming that root and starts Wings with it

#### Scenario: Wings configuration follows a change

- **WHEN** the panel changes the node configuration
- **THEN** the agent rewrites the Wings configuration and restarts Wings

#### Scenario: Wings configuration survives an agent restart

- **WHEN** the agent restarts
- **THEN** it renders the Wings configuration from the configuration it holds and Wings boots against it

### Requirement: Node agent enrolls and fetches its desired configuration

On startup the agent SHALL use its `config.yml` token to enroll a certificate when none exists, write the certificate, key, and CA to its PKI directory, serve its control endpoint over mTLS, and fetch and apply its desired configuration. The node token pair SHALL authenticate Wings, activity, and SFTP-forwarding calls to the panel.

#### Scenario: Fresh node enrolls from config.yml

- **WHEN** the agent starts with a `config.yml` from the panel and no certificate material
- **THEN** it posts a CSR with its node token, writes the returned certificate and CA, and serves its control endpoint over mTLS

#### Scenario: Agent fetches desired configuration

- **WHEN** the node enrollment succeeds
- **THEN** the agent fetches its desired configuration from the panel and applies it

#### Scenario: Wings and panel calls use the node token

- **WHEN** the agent renders Wings' configuration or reports activity to the panel
- **THEN** the node's `token_id` and `token` from `config.yml` are used

#### Scenario: Panel CA mismatch is refused

- **WHEN** the panel's enrollment response carries a CA certificate different from the one in the node's `config.yml`
- **THEN** the agent refuses the enrollment and does not serve the control endpoint

### Requirement: Node agent configures Incus

The agent SHALL create and update the Incus storage pools, networks, and profiles the node needs from the node configuration the panel pushes, and SHALL report a refusal or failure with the Incus reason instead of leaving the node half-configured.

#### Scenario: Storage pool created from the node configuration

- **WHEN** the panel pushes a node configuration naming an Incus storage pool
- **THEN** the agent creates the pool in Incus and reports it

#### Scenario: Existing pool left untouched

- **WHEN** the pool already exists with the same definition
- **THEN** the agent leaves it and reports success

#### Scenario: Refusal reported

- **WHEN** Incus refuses a pool or network change
- **THEN** the agent reports the failure with the Incus reason

### Requirement: Node status snapshot comes from the node

The agent SHALL build the status snapshot from the node's own sources — Incus, Wings, the node firewall, and the host — so the report is what the node holds and not what the panel last sent it.

#### Scenario: Snapshot reflects the node

- **WHEN** an instance exists in Incus that the panel never created
- **THEN** the snapshot reports it with its state

#### Scenario: Service unhealthy

- **WHEN** Wings or Incus does not answer
- **THEN** the snapshot reports that service unhealthy with the reason and still reports the rest of the node

### Requirement: Node data port

The agent SHALL serve a browser-reachable data port that carries console text, VNC and file download and upload, accepts only a single-use ticket the node minted, and never serves an action. The data port SHALL serve TLS with the configured certificate, or bind loopback behind a terminator or tunnel. The control port SHALL stay reachable only by the panel over mTLS.

#### Scenario: Browser reaches the node directly

- **WHEN** a browser opens a console with a ticket from the panel
- **THEN** the console bytes travel between the browser and the node's data port without crossing the panel

#### Scenario: Data port refuses an action

- **WHEN** a client posts an action to the data port
- **THEN** the node refuses it

### Requirement: Node storage locations

The node container SHALL expose the host root at `/host` with shared propagation and the agent SHALL make each allowed storage parent resolve at its host absolute path inside the container. The agent SHALL create and reconcile a directory storage location inside an allowed parent, SHALL refuse a directory location outside every parent with a validation error, and SHALL NOT apply the parent rule to a block location (a ZFS dataset, LVM volume group, or Ceph pool used only for instance disks).

#### Scenario: Location created inside a declared parent

- **WHEN** the panel defines a location under a declared parent
- **THEN** the agent creates it and reports its capacity and usage in the snapshot

#### Scenario: Location outside the parents refused

- **WHEN** the panel defines a location outside every declared parent
- **THEN** the agent refuses it with a validation error naming the parent rule

#### Scenario: New mount under a parent appears

- **WHEN** an operator mounts a new filesystem under a declared parent on the host
- **THEN** the node container sees it without being recreated

#### Scenario: Wings works in a placed location

- **WHEN** a game server's data directory is placed on a location and a file is managed through Wings
- **THEN** Wings reads and writes the file in the location and the game container is started with that directory mounted

#### Scenario: Incus instance disk on a location

- **WHEN** a VM or container is created on a pool whose source is a location
- **THEN** the agent creates it through Incus without reading or writing the location's path itself
