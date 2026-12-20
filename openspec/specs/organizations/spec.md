# Organizations Specification

## Purpose

Multi-tenant organizations that group users with roles and invitations and own the servers and volumes within the panel.

## Requirements

### Requirement: Organization record
Every organization SHALL have a unique id, a unique slug, a name, an optional logo, and a set of members with roles. A slug SHALL be lowercase, trimmed, and unique; a duplicate slug SHALL be rejected.

#### Scenario: Create organization
- **WHEN** a user creates an organization with a unique name and slug
- **THEN** the organization exists and the creator is its owner

#### Scenario: Duplicate slug rejected
- **WHEN** a user creates an organization with a slug already in use
- **THEN** the response is 409

### Requirement: Organization membership and roles
An organization SHALL have members with at least an owner, admin, and member role. An owner SHALL manage the organization, its members, and its settings; an admin SHALL manage members and resources; a member SHALL act only on resources the organization grants them. A member SHALL NOT grant a role above their own.

#### Scenario: Owner invites member
- **WHEN** an organization owner invites an email address as a member
- **THEN** a pending invitation exists for that address

#### Scenario: Member cannot escalate
- **WHEN** a member tries to assign the owner role to another user
- **THEN** the request is refused with 403

#### Scenario: Remove member
- **WHEN** an owner removes a member
- **THEN** the member loses access to the organization's resources

### Requirement: Organization invitations
An invitation SHALL be accepted or rejected by the invited user and SHALL expire. Accepting an invitation SHALL add the user to the organization with the invited role. An invitation for an identity already a member SHALL be refused. The invitations form SHALL offer the role choice through an accessible combobox select consistent with the rest of the interface.

#### Scenario: Accept invitation
- **WHEN** the invited user accepts a valid invitation
- **THEN** they become a member with the invited role

#### Scenario: Invite with chosen role
- **WHEN** an organization owner chooses the admin role from the invitations select and submits an email address
- **THEN** the invitation is created with the admin role

#### Scenario: Expired invitation refused
- **WHEN** an invitation past its expiry is accepted
- **THEN** the acceptance is refused

#### Scenario: Duplicate membership refused
- **WHEN** an invitation targets an existing member
- **THEN** the invitation is refused with 409

### Requirement: Organization owns servers and volumes
Servers and volumes SHALL belong to exactly one owner, which is an organization or a user. A resource owned by an organization SHALL be visible and operable to that organization's members according to their role and to administrators. Transferring ownership between an organization and a user SHALL require owner or administrator permission.

#### Scenario: Organization member sees organization servers
- **WHEN** a member of an organization lists servers
- **THEN** the organization's servers appear alongside their personal servers

#### Scenario: Outsider cannot see organization server
- **WHEN** a user outside the organization asks for one of its servers
- **THEN** the request is refused as if the server did not exist

#### Scenario: Ownership transfer
- **WHEN** an organization owner transfers a server to their personal account
- **THEN** the server's owner becomes the user

### Requirement: Active organization selection
A user belonging to multiple organizations SHALL select an active organization that scopes resource creation and listing in the interface. The active organization SHALL persist across sessions.

#### Scenario: Switch active organization
- **WHEN** a user switches the active organization
- **THEN** newly created resources are owned by the selected organization and the choice persists after reload

### Requirement: Organization settings view
The interface SHALL provide organization management with settings, people, roles, and audit log navigation links for members, invitations, roles, organization-scoped API keys, and audit history. The organization list SHALL live in the account and organization menu at the bottom of the main sidebar, listing Personal before the account's organizations, and SHALL offer creating and managing an organization. The audit view SHALL show the full log to owners and admins and own entries to a member.

#### Scenario: View organization people
- **WHEN** an owner opens the organization people view
- **THEN** members and pending invitations appear with their roles

#### Scenario: Create organization from menu
- **WHEN** a user creates an organization from the account and organization menu
- **THEN** the new organization appears and becomes selectable

#### Scenario: Personal clears the active organization
- **WHEN** a user opens the sidebar account and organization menu with an active organization and chooses Personal
- **THEN** the active organization is cleared and Personal appears before the account's organizations

#### Scenario: Personal offered without organizations
- **WHEN** an account belonging to no organization opens the sidebar account and organization menu
- **THEN** Personal is still offered as an organization option

#### Scenario: Owner opens organization audit log
- **WHEN** an owner opens the organization audit log view
- **THEN** the organization's audit entries appear

#### Scenario: Member sees own organization entries
- **WHEN** a regular member opens the organization audit log view
- **THEN** only entries where that member is the actor appear

#### Scenario: Audit link follows membership
- **WHEN** a non-member opens an organization audit log link
- **THEN** the API refuses the request as not found and no entries are shown

### Requirement: Admin organization management
Administrators SHALL list, inspect, update, and delete organizations and manage their memberships. Deleting an organization that still owns servers SHALL be refused.

#### Scenario: Admin lists organizations
- **WHEN** an administrator opens the organizations admin page
- **THEN** every organization appears

#### Scenario: Delete organization with servers refused
- **WHEN** an administrator deletes an organization that still owns a server
- **THEN** the response is 409
