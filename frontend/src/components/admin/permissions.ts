import type { UserView } from "@/client"
import { isCapabilityAvailable } from "./capabilities"

/// The subset of the session response the admin shell needs to authorize
/// navigation and routes.
export type AdminSession = Pick<UserView, "is_admin" | "permissions"> & {
  roles?: string[] | null
}

/// The special permission held only by the built-in Root Admin role.
export const ROOT_ADMIN_PERMISSION = "root admin"

/// The built-in role name reported by the panel.
export const ROOT_ADMIN_ROLE = "Root Admin"

function permissionList(session: AdminSession): readonly string[] | null {
  return Array.isArray(session.permissions) ? session.permissions : null
}

/// Whether the session is a Root Admin, which bypasses every permission check.
export function isRootAdmin(session: AdminSession): boolean {
  if ((session.roles ?? []).includes(ROOT_ADMIN_ROLE)) {
    return true
  }

  const permissions = permissionList(session)

  if (permissions !== null) {
    return permissions.includes(ROOT_ADMIN_PERMISSION)
  }

  return session.is_admin
}

/// Whether the session holds one exact permission, or is a Root Admin.
export function hasPermission(
  session: AdminSession,
  permission: string,
): boolean {
  if (isRootAdmin(session)) {
    return true
  }

  const permissions = permissionList(session)

  if (permissions !== null) {
    return permissions.includes(permission)
  }

  return session.is_admin
}

/// Whether the session holds any of the listed permissions.
export function hasAnyPermission(
  session: AdminSession,
  permissions: readonly string[],
): boolean {
  return permissions.some((permission) => hasPermission(session, permission))
}

/// Whether the session may enter the administration area at all.
export function canAccessAdmin(session: AdminSession): boolean {
  if (isRootAdmin(session) || session.is_admin) {
    return true
  }

  const permissions = permissionList(session)

  return permissions !== null && permissions.length > 0
}

/// One entry of the administration navigation.
export type AdminSection = {
  key:
    | "nodes"
    | "users"
    | "access"
    | "organizations"
    | "servers"
    | "settings"
    | "volumes"
    | "networking"
    | "monitoring"
  label: string
  to:
    | "/admin/nodes"
    | "/admin/users"
    | "/admin/access"
    | "/admin/organizations"
    | "/admin/servers"
    | "/admin/settings"
    | "/admin/volumes"
    | "/admin/networking"
    | "/admin/monitoring"
  permissions: readonly string[]
  capability?: "volumes" | "networking" | "monitoring"
}

/// The admin sections in navigation order. Each entry names the permissions
/// that make it reachable; a Root Admin bypasses the permission check, while
/// capability availability still gates integration-pending sections.
export const ADMIN_SECTIONS: readonly AdminSection[] = [
  {
    key: "nodes",
    label: "Nodes",
    to: "/admin/nodes",
    permissions: ["node list"],
  },
  {
    key: "users",
    label: "Users",
    to: "/admin/users",
    permissions: ["user list"],
  },
  {
    key: "access",
    label: "Access Control",
    to: "/admin/access",
    permissions: ["role list"],
  },
  {
    key: "organizations",
    label: "Organizations",
    to: "/admin/organizations",
    permissions: ["organization list"],
  },
  {
    key: "servers",
    label: "Servers",
    to: "/admin/servers",
    permissions: ["server list"],
  },
  {
    key: "settings",
    label: "General Settings",
    to: "/admin/settings",
    permissions: ["settings view", "settings list"],
  },
  {
    key: "volumes",
    label: "Volumes",
    to: "/admin/volumes",
    permissions: ["volume list"],
    capability: "volumes",
  },
  {
    key: "networking",
    label: "Networking",
    to: "/admin/networking",
    permissions: ["network list"],
    capability: "networking",
  },
  {
    key: "monitoring",
    label: "Monitoring",
    to: "/admin/monitoring",
    permissions: ["monitoring view"],
    capability: "monitoring",
  },
]

/// Whether a section is available to the session.
export function canSeeSection(
  session: AdminSession,
  section: AdminSection,
): boolean {
  if (
    section.capability !== undefined &&
    !isCapabilityAvailable(section.capability)
  ) {
    return false
  }

  return hasAnyPermission(session, section.permissions)
}

/// The sections the session may see in navigation.
export function visibleSections(session: AdminSession): AdminSection[] {
  return ADMIN_SECTIONS.filter((section) => canSeeSection(session, section))
}

/// Whether a route's permission list admits the session.
export function canUsePermissions(
  session: AdminSession,
  permissions: readonly string[],
): boolean {
  return hasAnyPermission(session, permissions)
}
