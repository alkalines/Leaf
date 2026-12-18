# Spec Delta

## MODIFIED Requirements

### Requirement: Organization settings view
The interface SHALL provide organization management with settings, people, roles, and audit log navigation links for members, invitations, roles, organization-scoped API keys, and audit history. The organization switcher SHALL live at the bottom of the main sidebar, listing Personal before the account's organizations, and SHALL offer creating and managing an organization. The audit view SHALL show the full log to owners and admins and own entries to a member.

#### Scenario: View organization people
- **WHEN** an owner opens the organization people view
- **THEN** members and pending invitations appear with their roles

#### Scenario: Create organization from switcher
- **WHEN** a user creates an organization from the switcher
- **THEN** the new organization appears and becomes selectable

#### Scenario: Personal clears the active organization
- **WHEN** a user opens the sidebar organization switcher with an active organization and chooses Personal
- **THEN** the active organization is cleared and Personal appears before the account's organizations

#### Scenario: Personal offered without organizations
- **WHEN** an account belonging to no organization opens the sidebar organization switcher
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
