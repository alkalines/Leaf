/// Query keys local to the admin console so each mutation invalidates exactly
/// the reads its screens own.
export const adminKeys = {
  permissions: ["admin", "permissions"] as const,
  roleNodes: ["admin", "role-nodes"] as const,
  roles: ["admin", "roles"] as const,
  organizations: ["admin", "organizations"] as const,
  organizationMembers: (id: string) =>
    ["admin", "organizations", id, "members"] as const,
  organizationInvitations: (id: string) =>
    ["admin", "organizations", id, "invitations"] as const,
  servers: (ownerId: string, organizationId: string) =>
    ["admin", "servers", ownerId, organizationId] as const,
  branding: ["admin", "branding"] as const,
  ssoProviders: ["admin", "sso-providers"] as const,
}
