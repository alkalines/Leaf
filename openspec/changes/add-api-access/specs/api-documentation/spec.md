# Spec Delta

## Purpose

Developer-facing documentation for the panel HTTP API published in GitHub, with an endpoint reference derived from the published OpenAPI document and no in-app endpoints table.

## ADDED Requirements

### Requirement: GitHub developer documentation
The repository SHALL publish the panel API developer documentation in GitHub covering the base URL, bearer authentication with API keys and administrator API credentials, problem+json errors, pagination, filtering, rate limits, permission semantics, and an endpoint reference derived from the published OpenAPI document. The GitHub documentation SHALL be the single developer-facing endpoint reference and SHALL NOT be duplicated in the administration interface.

#### Scenario: Developer finds endpoint reference
- **WHEN** a developer opens the GitHub developer documentation
- **THEN** the endpoint reference lists each published method, path, summary, authentication requirements, request and response shapes, and error codes

#### Scenario: Authentication documented
- **WHEN** a developer reads the authentication guide
- **THEN** it explains creating an administrator API credential or personal or organization API key, the one-time secret, bearer usage, allowed IPs, logging, and revocation

#### Scenario: Documentation tracks OpenAPI
- **WHEN** the documentation check compares the endpoint reference with the published OpenAPI document
- **THEN** every published endpoint appears in the documentation and no removed endpoint remains

### Requirement: No in-app endpoint table
The administration API Credentials screen SHALL NOT render an API endpoints table or fetch the OpenAPI document to display endpoints; endpoint documentation SHALL live in the GitHub developer documentation.

#### Scenario: API Credentials has no endpoints table
- **WHEN** an administrator opens the API Credentials screen
- **THEN** no API endpoints table is rendered and no `/api/v1/openapi.json` request is made
