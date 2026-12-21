## MODIFIED Requirements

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
- **THEN** motion is limited to brief color or opacity feedback, and no slide, zoom, scale, or transform transition runs, except the sidebar category disclosure

## ADDED Requirements

### Requirement: Sidebar category disclosure motion
A sidebar category SHALL reveal and hide its links with a height and opacity transition of at most 200ms, and its chevron SHALL rotate with the same timing. When the user prefers reduced motion, the category SHALL change state without the transition.

#### Scenario: Expanding a category animates
- **WHEN** an administrator expands the Monitoring category
- **THEN** its links grow into place and fade in within 200ms while the chevron rotates to point up

#### Scenario: Reduced motion is instant
- **WHEN** a user who prefers reduced motion expands a category
- **THEN** its links appear at once without a height, opacity, or rotation transition

### Requirement: Sidebar navigation preloads on intent
Sidebar and in-app links SHALL start loading their destination route when the pointer rests on the link or the link receives focus, so the first click on a screen does not wait for the route's code.

#### Scenario: Hover preloads the route
- **WHEN** an administrator rests the pointer on the Storage link and then clicks it
- **THEN** the Storage route's code was already requested before the click
