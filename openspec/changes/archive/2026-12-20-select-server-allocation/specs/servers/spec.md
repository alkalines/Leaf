# Spec Delta

## MODIFIED Requirements

### Requirement: Container creation dialog
The container creation dialog SHALL offer Pelican's create-server fields with an Egg select, a Startup command select, and a Docker image select drawn from the selected egg, SHALL offer an Allocation select listing Automatic plus the free allocations of the selected node, SHALL omit Template, ISO, Hostname, Plan, and IPv6, and SHALL create a kind `game` request carrying the chosen egg, startup command, image, and, when one is selected, allocation id.

#### Scenario: Container dialog asks the Pelican fields with an egg
- **WHEN** the user opens the creation dialog from the containers list
- **THEN** it shows Name, External ID, Node, Owner, Allocation, Egg, Startup command, Docker image, Cores, Memory MB, Disk GB, Swap, CPU threads, OOM killer, Allocation limit, Database limit, and Backup limit, and shows no Template, ISO, Hostname, Plan, or IPv6

#### Scenario: Allocation options follow the node
- **WHEN** the user picks a node in the container dialog
- **THEN** the Allocation select lists Automatic and the free allocations of that node as displayed addresses

#### Scenario: Container creation sends the chosen allocation
- **WHEN** the user selects a free allocation in the container dialog and submits it
- **THEN** the request carries that allocation id

#### Scenario: Automatic allocation omits the allocation id
- **WHEN** the user leaves the Allocation select on Automatic and submits it
- **THEN** the request omits the allocation id

#### Scenario: Startup command and image follow the egg
- **WHEN** the user picks an egg in the container dialog
- **THEN** the Startup command options are that egg's startup commands and the Docker image options are that egg's images, each with its first option selected

#### Scenario: Container creation sends its egg and startup
- **WHEN** the user fills the container dialog and submits it
- **THEN** the request carries kind `game`, the chosen `egg_id`, `startup`, and `image`, and no template, ISO, hostname, plan, or IPv6

#### Scenario: Container creation requires an egg
- **WHEN** no egg is chosen in the container dialog
- **THEN** the Create action is disabled

### Requirement: Virtual machine creation dialog
The virtual machine creation dialog SHALL keep Name, Hostname, Node, Owner, Template, ISO, Plan, IPv6, and the resource fields, and SHALL NOT offer an Allocation select. Its Template options SHALL be VM templates only.

#### Scenario: Virtual machine dialog keeps the ISO field
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** it shows ISO, Hostname, Plan, and IPv6

#### Scenario: Virtual machine dialog lists only VM templates
- **WHEN** the user opens the Template select from the virtual machines list
- **THEN** it lists VM templates and omits container templates

#### Scenario: Virtual machine dialog omits the allocation select
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** no Allocation select appears
