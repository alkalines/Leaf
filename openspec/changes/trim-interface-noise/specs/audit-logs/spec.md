## ADDED Requirements

### Requirement: Readable audit outcomes
The audit log SHALL show a successful outcome in the success color and a failed or denied outcome in the destructive color, independent of the installation's brand colors.

#### Scenario: Success is readable with a dark brand color
- **WHEN** an administrator opens Audit Logs in the dark theme with a dark primary color
- **THEN** successful entries show their outcome in the success color
