import type { UserView } from "@/client"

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
    | "network"
    | "firewall"
    | "storage"
    | "nodes"
    | "backups"
    | "databases"
    | "mounts"
    | "monitoring"
    | "operations"
    | "activity"
    | "health"
    | "logs"
    | "webhooks"
    | "vms"
    | "containers"
    | "eggs"
    | "operating-systems"
    | "users"
    | "organizations"
    | "panel-settings"
    | "virtualization-settings"
    | "container-settings"
    | "access-controls"
    | "extensions"
    | "billing-invoices"
    | "billing-expenses"
    | "billing-products"
    | "billing-payment-gateways"
    | "billing-integrations"
    | "audit-logs"
  label: string
  to:
    | "/admin/network"
    | "/admin/firewall"
    | "/admin/storage"
    | "/admin/nodes"
    | "/admin/backups"
    | "/admin/databases"
    | "/admin/mounts"
    | "/admin/monitoring"
    | "/admin/operations"
    | "/admin/activity"
    | "/admin/health"
    | "/admin/logs"
    | "/admin/webhooks"
    | "/admin/servers/vms"
    | "/admin/servers/containers"
    | "/admin/eggs"
    | "/admin/servers/operating-systems"
    | "/admin/users"
    | "/admin/organizations"
    | "/admin/settings"
    | "/admin/settings/virtualization"
    | "/admin/settings/containers"
    | "/admin/settings/access-controls"
    | "/admin/extensions"
    | "/admin/billing/invoices"
    | "/admin/billing/expenses"
    | "/admin/billing/products"
    | "/admin/billing/payment-gateways"
    | "/admin/billing/integrations"
    | "/admin/audit-logs"
  permissions: readonly string[]
}

/// A collapsible group of administration sections.
export type AdminCategory = {
  key:
    | "infrastructure"
    | "monitoring"
    | "servers"
    | "directory"
    | "settings"
    | "billing"
  label: string
  sections: readonly AdminSection[]
}

/// The admin sections in navigation order. Each entry names the permissions
/// that make it reachable; a Root Admin bypasses the permission check.
/// Placeholders without a capability permission yet are gated by `root admin`.
export const ADMIN_SECTIONS: readonly AdminSection[] = [
  {
    key: "network",
    label: "Network",
    to: "/admin/network",
    permissions: ["network list", "ip-pool list", "dns list"],
  },
  {
    key: "firewall",
    label: "Firewalls",
    to: "/admin/firewall",
    permissions: ["firewall list"],
  },
  {
    key: "storage",
    label: "Storage",
    to: "/admin/storage",
    permissions: ["storage list", "volume list"],
  },
  {
    key: "nodes",
    label: "Nodes",
    to: "/admin/nodes",
    permissions: ["node list"],
  },
  {
    key: "backups",
    label: "Backups",
    to: "/admin/backups",
    permissions: ["backup list"],
  },
  {
    key: "databases",
    label: "Databases",
    to: "/admin/databases",
    permissions: ["database list", "database view"],
  },
  {
    key: "mounts",
    label: "Mounts",
    to: "/admin/mounts",
    permissions: ["mount list", "mount view"],
  },
  {
    key: "monitoring",
    label: "Monitoring",
    to: "/admin/monitoring",
    permissions: ["monitoring view"],
  },
  {
    key: "operations",
    label: "Operations",
    to: "/admin/operations",
    permissions: ["monitoring view", "log list"],
  },
  {
    key: "activity",
    label: "Activity",
    to: "/admin/activity",
    permissions: ["log list"],
  },
  {
    key: "health",
    label: "Health",
    to: "/admin/health",
    permissions: ["health view"],
  },
  {
    key: "logs",
    label: "Logs",
    to: "/admin/logs",
    permissions: ["log list", "log view"],
  },
  {
    key: "webhooks",
    label: "Webhooks",
    to: "/admin/webhooks",
    permissions: ["log list"],
  },
  {
    key: "vms",
    label: "VMs",
    to: "/admin/servers/vms",
    permissions: ["server list"],
  },
  {
    key: "containers",
    label: "Containers",
    to: "/admin/servers/containers",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "eggs",
    label: "Eggs",
    to: "/admin/eggs",
    permissions: ["egg list", "egg view"],
  },
  {
    key: "operating-systems",
    label: "Operating Systems",
    to: "/admin/servers/operating-systems",
    permissions: ["media list"],
  },
  {
    key: "users",
    label: "Users",
    to: "/admin/users",
    permissions: ["user list"],
  },
  {
    key: "organizations",
    label: "Organizations",
    to: "/admin/organizations",
    permissions: ["organization list"],
  },
  {
    key: "panel-settings",
    label: "Panel Settings",
    to: "/admin/settings",
    permissions: [
      "settings view",
      "settings list",
      "panel view",
      "panel update",
      "api-credential list",
      "notice list",
      "email list",
      "email view",
      "recipe list",
    ],
  },
  {
    key: "virtualization-settings",
    label: "Virtualization Settings",
    to: "/admin/settings/virtualization",
    permissions: [
      "plan list",
      "recipe list",
      "panel view",
      "clustering list",
      "import list",
      "baremetal list",
      "load-balancer list",
      "passthrough list",
      "node list",
    ],
  },
  {
    key: "container-settings",
    label: "Container Settings",
    to: "/admin/settings/containers",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "access-controls",
    label: "Access Controls",
    to: "/admin/settings/access-controls",
    permissions: ["role list"],
  },
  {
    key: "extensions",
    label: "Extensions",
    to: "/admin/extensions",
    permissions: ["settings view", "settings list"],
  },
  {
    key: "billing-invoices",
    label: "Invoices",
    to: "/admin/billing/invoices",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "billing-expenses",
    label: "Expenses",
    to: "/admin/billing/expenses",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "billing-products",
    label: "Products",
    to: "/admin/billing/products",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "billing-payment-gateways",
    label: "Payment Gateways",
    to: "/admin/billing/payment-gateways",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "billing-integrations",
    label: "Custom Integrations",
    to: "/admin/billing/integrations",
    permissions: [ROOT_ADMIN_PERMISSION],
  },
  {
    key: "audit-logs",
    label: "Audit Logs",
    to: "/admin/audit-logs",
    permissions: ["log list"],
  },
]

function section(key: AdminSection["key"]): AdminSection {
  const entry = ADMIN_SECTIONS.find((item) => item.key === key)

  if (!entry) {
    throw new Error(`[Leaf] Unknown administration section "${key}"`)
  }

  return entry
}

/// Administration categories in navigation order.
export const ADMIN_CATEGORIES: readonly AdminCategory[] = [
  {
    key: "infrastructure",
    label: "Infrastructure",
    sections: [
      section("network"),
      section("firewall"),
      section("storage"),
      section("nodes"),
      section("backups"),
      section("databases"),
      section("mounts"),
    ],
  },
  {
    key: "monitoring",
    label: "Monitoring",
    sections: [
      section("monitoring"),
      section("operations"),
      section("activity"),
      section("health"),
      section("logs"),
      section("webhooks"),
    ],
  },
  {
    key: "servers",
    label: "Servers",
    sections: [
      section("vms"),
      section("containers"),
      section("eggs"),
      section("operating-systems"),
    ],
  },
  {
    key: "directory",
    label: "Directory",
    sections: [section("users"), section("organizations")],
  },
  {
    key: "settings",
    label: "Settings",
    sections: [
      section("panel-settings"),
      section("virtualization-settings"),
      section("container-settings"),
      section("access-controls"),
      section("extensions"),
    ],
  },
  {
    key: "billing",
    label: "Billing",
    sections: [
      section("billing-invoices"),
      section("billing-expenses"),
      section("billing-products"),
      section("billing-payment-gateways"),
      section("billing-integrations"),
    ],
  },
]

/// Sections rendered outside every category, as root navigation links.
export const ADMIN_ROOT_SECTIONS: readonly AdminSection[] = [
  section("audit-logs"),
]

/// The sections the session may see in navigation.
export function visibleSections(session: AdminSession): AdminSection[] {
  return ADMIN_SECTIONS.filter((section) =>
    hasAnyPermission(session, section.permissions),
  )
}

/// The root sections the session may see in navigation.
export function visibleRootSections(session: AdminSession): AdminSection[] {
  return ADMIN_ROOT_SECTIONS.filter((section) =>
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
