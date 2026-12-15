# Spec Delta

## Purpose

Installing and booting servers from ISO images, for administrators and end users.

## ADDED Requirements

### Requirement: ISO library
An administrator SHALL list, add, edit, and delete ISOs with a name, URL or file, distribution, architecture, and media group. Adding an ISO SHALL download it as a task and report progress. An ISO in use by a server SHALL NOT be deleted until detached.

#### Scenario: Add ISO by URL
- **WHEN** an administrator adds an ISO by URL
- **THEN** the download task runs and the ISO appears when complete

#### Scenario: Delete ISO in use refused
- **WHEN** an administrator deletes an ISO attached to a server
- **THEN** the response is 409

### Requirement: ISO download and media groups
An administrator SHALL download an ISO from a URL and SHALL manage media groups that restrict which users can see which ISOs. A user SHALL see only ISOs in groups allowed for their account or plan.

#### Scenario: Media group restricts visibility
- **WHEN** an ISO belongs to a media group not allowed for a user
- **THEN** the user's ISO list omits it

#### Scenario: ISO download task
- **WHEN** an administrator triggers an ISO download
- **THEN** a task records the download and reports progress

### Requirement: Attach ISO to server
An administrator or a user with ISO permission SHALL attach an ISO to a server's primary or secondary CD-ROM and detach it. Attaching SHALL support setting the CD-ROM as the boot device. A server SHALL NOT have two ISOs attached to the same CD-ROM slot.

#### Scenario: Attach primary ISO
- **WHEN** the owner attaches an ISO to the primary CD-ROM
- **THEN** the server reports the ISO on that CD-ROM

#### Scenario: Boot from ISO
- **WHEN** the owner attaches an ISO and requests boot from CD-ROM
- **THEN** the server boots the ISO on the next power cycle

#### Scenario: Second ISO on same slot refused
- **WHEN** the owner attaches another ISO to an occupied CD-ROM slot
- **THEN** the response is 409

### Requirement: End-user ISOs
A user with end-user ISO permission SHALL add a personal ISO by URL, list personal ISOs, and delete them. A personal ISO SHALL be usable only by its owner.

#### Scenario: Personal ISO added
- **WHEN** a user adds a personal ISO by URL
- **THEN** the ISO appears in the user's list and can be attached to their servers

#### Scenario: Other user cannot use personal ISO
- **WHEN** another user tries to attach the personal ISO
- **THEN** the response is 404
