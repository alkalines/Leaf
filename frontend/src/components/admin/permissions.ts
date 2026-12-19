import type { UserView } from "@/client"
import type { MessageKey } from "@/lib/i18n"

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
    | "media-templates"
    | "media-isos"
    | "media-groups"
    | "storage"
    | "network"
    | "dns"
    | "firewall"
    | "backups"
    | "eggs"
    | "mounts"
    | "databases"
    | "operations"
    | "activity"
    | "webhooks"
    | "logs"
    | "health"
    | "audit-logs"
    | "clustering"
    | "platform"
    | "panel"
    | "extensions"
  labelKey: MessageKey
  to:
    | "/admin/nodes"
    | "/admin/users"
    | "/admin/access"
    | "/admin/organizations"
    | "/admin/servers"
    | "/admin/settings"
    | "/admin/media/templates"
    | "/admin/media/isos"
    | "/admin/media/groups"
    | "/admin/storage"
    | "/admin/network"
    | "/admin/dns"
    | "/admin/firewall"
    | "/admin/backups"
    | "/admin/eggs"
    | "/admin/mounts"
    | "/admin/databases"
    | "/admin/operations"
    | "/admin/activity"
    | "/admin/webhooks"
    | "/admin/logs"
    | "/admin/health"
    | "/admin/audit-logs"
    | "/admin/clustering"
    | "/admin/platform"
    | "/admin/panel"
    | "/admin/extensions"
  permissions: readonly string[]
}

/// A collapsible group of administration sections.
export type AdminCategory = {
  key: "infrastructure" | "access" | "operations" | "media" | "system"
  labelKey: MessageKey
  sections: readonly AdminSection[]
}

/// The admin sections in navigation order. Each entry names the permissions
/// that make it reachable; a Root Admin bypasses the permission check.
export const ADMIN_SECTIONS: readonly AdminSection[] = [
  {
    key: "nodes",
    labelKey: "admin.nav.section.nodes",
    to: "/admin/nodes",
    permissions: ["node list"],
  },
  {
    key: "users",
    labelKey: "admin.nav.section.users",
    to: "/admin/users",
    permissions: ["user list"],
  },
  {
    key: "access",
    labelKey: "admin.nav.section.access",
    to: "/admin/access",
    permissions: ["role list"],
  },
  {
    key: "organizations",
    labelKey: "admin.nav.section.organizations",
    to: "/admin/organizations",
    permissions: ["organization list"],
  },
  {
    key: "servers",
    labelKey: "admin.nav.section.servers",
    to: "/admin/servers",
    permissions: ["server list"],
  },
  {
    key: "settings",
    labelKey: "admin.nav.section.settings",
    to: "/admin/settings",
    permissions: ["settings view", "settings list"],
  },
  {
    key: "media-templates",
    labelKey: "admin.nav.section.mediaTemplates",
    to: "/admin/media/templates",
    permissions: ["media list"],
  },
  {
    key: "media-isos",
    labelKey: "admin.nav.section.mediaIsos",
    to: "/admin/media/isos",
    permissions: ["media list"],
  },
  {
    key: "media-groups",
    labelKey: "admin.nav.section.mediaGroups",
    to: "/admin/media/groups",
    permissions: ["media list"],
  },
  {
    key: "storage",
    labelKey: "admin.nav.section.storage",
    to: "/admin/storage",
    permissions: ["storage list", "volume list"],
  },
  {
    key: "network",
    labelKey: "admin.nav.section.network",
    to: "/admin/network",
    permissions: ["network list", "ip-pool list"],
  },
  {
    key: "dns",
    labelKey: "admin.nav.section.dns",
    to: "/admin/dns",
    permissions: ["dns list"],
  },
  {
    key: "firewall",
    labelKey: "admin.nav.section.firewall",
    to: "/admin/firewall",
    permissions: ["firewall list"],
  },
  {
    key: "backups",
    labelKey: "admin.nav.section.backups",
    to: "/admin/backups",
    permissions: ["backup list"],
  },
  {
    key: "eggs",
    labelKey: "admin.nav.section.eggs",
    to: "/admin/eggs",
    permissions: ["egg list", "egg view"],
  },
  {
    key: "mounts",
    labelKey: "admin.nav.section.mounts",
    to: "/admin/mounts",
    permissions: ["mount list", "mount view"],
  },
  {
    key: "databases",
    labelKey: "admin.nav.section.databases",
    to: "/admin/databases",
    permissions: ["database list", "database view"],
  },
  {
    key: "operations",
    labelKey: "admin.nav.section.operations",
    to: "/admin/operations",
    permissions: ["monitoring view", "log list"],
  },
  {
    key: "audit-logs",
    labelKey: "admin.nav.section.auditLogs",
    to: "/admin/audit-logs",
    permissions: ["log list"],
  },
  {
    key: "activity",
    labelKey: "admin.nav.section.activity",
    to: "/admin/activity",
    permissions: ["log list"],
  },
  {
    key: "webhooks",
    labelKey: "admin.nav.section.webhooks",
    to: "/admin/webhooks",
    permissions: ["log list"],
  },
  {
    key: "logs",
    labelKey: "admin.nav.section.logs",
    to: "/admin/logs",
    permissions: ["log list", "log view"],
  },
  {
    key: "health",
    labelKey: "admin.nav.section.health",
    to: "/admin/health",
    permissions: ["health view"],
  },
  {
    key: "clustering",
    labelKey: "admin.nav.section.clustering",
    to: "/admin/clustering",
    permissions: [
      "clustering list",
      "import list",
      "baremetal list",
      "load-balancer list",
      "passthrough list",
      "node list",
    ],
  },
  {
    key: "platform",
    labelKey: "admin.nav.section.platform",
    to: "/admin/platform",
    permissions: [
      "plan list",
      "api-credential list",
      "notice list",
      "email list",
      "recipe list",
    ],
  },
  {
    key: "panel",
    labelKey: "admin.nav.section.panel",
    to: "/admin/panel",
    permissions: [
      "panel view",
      "panel update",
      "settings view",
      "settings list",
    ],
  },
  {
    key: "extensions",
    labelKey: "admin.nav.section.extensions",
    to: "/admin/extensions",
    permissions: ["settings view", "settings list"],
  },
]

function section(key: AdminSection["key"]): AdminSection {
  const entry = ADMIN_SECTIONS.find((item) => item.key === key)

  if (!entry) {
    throw new Error(`[Leaf] Unknown administration section "${key}"`)
  }

  return entry
}

/// Administration categories in navigation order. General Settings, Platform,
/// and Clustering deliberately share the System category.
export const ADMIN_CATEGORIES: readonly AdminCategory[] = [
  {
    key: "infrastructure",
    labelKey: "admin.nav.category.infrastructure",
    sections: [
      section("nodes"),
      section("servers"),
      section("storage"),
      section("network"),
      section("dns"),
      section("firewall"),
      section("backups"),
      section("eggs"),
      section("mounts"),
      section("databases"),
    ],
  },
  {
    key: "access",
    labelKey: "admin.nav.category.access",
    sections: [section("users"), section("access"), section("organizations")],
  },
  {
    key: "operations",
    labelKey: "admin.nav.category.operations",
    sections: [
      section("operations"),
      section("audit-logs"),
      section("activity"),
      section("webhooks"),
      section("logs"),
      section("health"),
    ],
  },
  {
    key: "media",
    labelKey: "admin.nav.category.media",
    sections: [
      section("media-templates"),
      section("media-isos"),
      section("media-groups"),
    ],
  },
  {
    key: "system",
    labelKey: "admin.nav.category.system",
    sections: [
      section("settings"),
      section("platform"),
      section("clustering"),
      section("panel"),
      section("extensions"),
    ],
  },
]

/// The sections the session may see in navigation.
export function visibleSections(session: AdminSession): AdminSection[] {
  return ADMIN_SECTIONS.filter((section) =>
    hasAnyPermission(session, section.permissions),
  )
}

/// The categories the session may see, dropping empty categories and
/// filtering each category's sections by permission.
export function visibleCategories(session: AdminSession): AdminCategory[] {
  return ADMIN_CATEGORIES.map((category) => ({
    ...category,
    sections: category.sections.filter((entry) =>
      hasAnyPermission(session, entry.permissions),
    ),
  })).filter((category) => category.sections.length > 0)
}

/// Whether a route's permission list admits the session.
export function canUsePermissions(
  session: AdminSession,
  permissions: readonly string[],
): boolean {
  return hasAnyPermission(session, permissions)
}
