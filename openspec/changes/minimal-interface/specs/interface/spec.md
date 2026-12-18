# Spec Delta

## ADDED Requirements

### Requirement: Minimal visual language
The interface SHALL use a flat, neutral visual language: surfaces share neutral background tokens and are separated by 1px borders, without decorative gradients, shadows, translucency, or blur; shell chrome SHALL be opaque. One brand accent is reserved for primary actions and selection, and semantic colors appear only on status indicators and key values. Radius, spacing, and type scales SHALL come from the shared tokens rather than per-screen values.

#### Scenario: Flat surfaces
- **WHEN** a user opens any screen
- **THEN** cards, panels, and tables use neutral surfaces separated by borders without gradient, shadow, or tinted backgrounds

#### Scenario: Single accent
- **WHEN** a screen renders primary actions and selection
- **THEN** only the primary and accent tokens color them while non-status surfaces stay neutral

#### Scenario: Status color is meaningful
- **WHEN** a server is running or failing
- **THEN** its status indicator and metric value carry the semantic color while the surrounding surface stays neutral

#### Scenario: Opaque chrome
- **WHEN** a user scrolls a page
- **THEN** the sidebar and header stay solid without translucent or blurred backgrounds

#### Scenario: Restrained motion
- **WHEN** a menu, dialog, or screen updates
- **THEN** motion is limited to brief color or opacity feedback without slide or zoom animation

### Requirement: Concise interface copy
Interface text SHALL be concise and direct: titles and labels name the thing or action in sentence case, descriptions state what a control does or when to use it in one sentence, and screens SHALL NOT contain marketing prose, filler, or repeated labels.

#### Scenario: Settings row copy
- **WHEN** an administrator opens a settings row
- **THEN** the label names the setting and the description states its effect without restating the label

#### Scenario: Empty state copy
- **WHEN** a screen has nothing to show
- **THEN** the empty state states the reason and the next action without promotional wording

## MODIFIED Requirements

### Requirement: Shared interface primitives
The interface SHALL build screens from shared primitives: a compact page header with a title, optional description, and actions; a flat neutral bordered surface; settings groups and rows with the label and description on the left and the control on the right; empty states with a centered icon, title, description, and optional action; and neutral summary cards whose color marks only the key value and status. Screens SHALL reuse these primitives rather than one-off styles.

#### Scenario: Settings rows align controls
- **WHEN** an administrator opens General Settings
- **THEN** branding and appearance settings appear as grouped rows with labels and descriptions on the left and controls on the right

#### Scenario: Empty state explains the next action
- **WHEN** a user opens the dashboard with no servers
- **THEN** an empty state shows an icon, title, explanation, and a create action

#### Scenario: Key details carry color
- **WHEN** the dashboard summarizes servers, running servers, and failing servers
- **THEN** each summary card presents its value with a distinct semantic tone while the card surface stays neutral
