## MODIFIED Requirements

### Requirement: Colors and accent
An administrator SHALL set the panel's primary color and accent color using a color picker with a swatch trigger, a hex input, and a popover with an area and channel sliders. The chosen colors SHALL apply to both light and dark palettes and to interactive controls. When a chosen color does not reach a 3:1 contrast ratio against the active theme's background, the interface SHALL render a lighter or darker shade of the same hue that does, without changing the saved color.

#### Scenario: Accent color applied
- **WHEN** an administrator sets an accent color
- **THEN** interactive controls render with the chosen accent in light and dark modes

#### Scenario: Color picker edits and saves a color
- **WHEN** an administrator enters a new primary hex color in the color picker and saves
- **THEN** the saved primary color is the new value

#### Scenario: Dark brand color stays visible in dark mode
- **WHEN** the primary color is `#0f172a` and the user switches to the dark theme
- **THEN** primary buttons render in a lighter shade of the same hue with at least 3:1 contrast against the background, and Panel Settings still shows `#0f172a`

#### Scenario: Readable color is unchanged
- **WHEN** the primary color already reaches 3:1 against the active theme's background
- **THEN** interactive controls render exactly that color
