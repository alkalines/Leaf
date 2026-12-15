# Spec Delta

## Purpose

Compute nodes that host server instances and run the panel's agent.

## ADDED Requirements

### Requirement: Admin node screen
Administrators SHALL have a screen listing nodes with their status and last-seen time, and allowing registration, edits, and removal. The screen is not reachable by non-admins.

#### Scenario: Admin sees node status
- **WHEN** an administrator opens the nodes screen
- **THEN** each node appears with its status and last-seen time

#### Scenario: Non-admin has no access
- **WHEN** a non-admin navigates to the admin nodes route
- **THEN** the interface keeps them out of it
