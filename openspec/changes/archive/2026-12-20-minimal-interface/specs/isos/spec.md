# Spec Delta

## MODIFIED Requirements

### Requirement: ISO download and media groups
An administrator SHALL download an ISO from a URL and SHALL manage media groups that restrict which users can see which ISOs. A media group MAY define an artwork override for its ISOs in the Operating Systems grid. A user SHALL see only ISOs in groups allowed for their account, organization, or plan.

#### Scenario: Media group restricts visibility
- **WHEN** an ISO belongs to a media group not allowed for a user
- **THEN** the user's ISO list omits it

#### Scenario: ISO download task
- **WHEN** an administrator triggers an ISO download
- **THEN** a task records the download and reports progress

#### Scenario: Media group artwork override
- **WHEN** an ISO belongs to a media group with artwork defined
- **THEN** the Operating Systems grid shows the media group artwork for that ISO instead of the distribution artwork or generic fallback

#### Scenario: Media group artwork optional
- **WHEN** a media group has no artwork defined
- **THEN** the Operating Systems grid uses the distribution artwork or generic fallback
