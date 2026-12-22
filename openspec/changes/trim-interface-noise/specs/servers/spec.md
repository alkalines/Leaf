## MODIFIED Requirements

### Requirement: SFTP credentials card
The SFTP Credentials card SHALL show IP, Username, Password, and the sftp:// URL as labelled values inside the card without nested boxes, with a Connect to SFTP button beside the URL; values SHALL be blurred until credentials are generated. When credentials exist, the card SHALL mask the username and password by default, and a ButtonGroup in the card header SHALL hold a loop-icon Generate/Regenerate button and an eye-icon Show/Hide toggle.

#### Scenario: SFTP fields are blurred before generation
- **WHEN** a user opens Server settings and no SFTP credentials exist
- **THEN** the SFTP Credentials card shows blurred IP, Username, Password, and URL values and a Generate button in the card header ButtonGroup

#### Scenario: Stored credentials are masked until revealed
- **WHEN** SFTP credentials exist and the user opens Server settings
- **THEN** the username, password, and URL mask the username, the card shows a Connect to SFTP button and a card header ButtonGroup with Regenerate and Show/Hide, and the toggle shows and hides the username and password

#### Scenario: SFTP credentials regenerate with the same button
- **WHEN** the user presses Regenerate in the card header ButtonGroup
- **THEN** new credentials are requested through the same endpoint and the card keeps them masked
