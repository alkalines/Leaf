# Spec Delta

## REMOVED Requirements

### Requirement: Email settings
**Reason**: Outgoing mail transport configuration, sender identity, validation and test mail, environment locks, and permissions now belong to the `mail` capability and the admin Mail screen.
**Migration**: Existing stored mail settings remain in place and are exposed through Mail settings; administrators configure and test the transport from `/admin/mail`.

### Requirement: Email templates
**Reason**: Template management with documented variables, validation, editing, and reset now belongs to the `mail` capability and the admin Mail screen.
**Migration**: Existing templates remain in place and are managed from Mail settings; default templates keep seeding once without overwriting edits.
