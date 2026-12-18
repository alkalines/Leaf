import type { ServerAccess } from "@/features/servers/access"

/// Every tab of the server detail screen.
export type ServerTab =
  | "overview"
  | "console"
  | "lifecycle"
  | "volumes"
  | "backups"
  | "firewall"
  | "configuration"
  | "containers"
  | "tools"
  | "console-settings"
  | "subusers"
  | "schedules"
  | "databases"
  | "mounts"
  | "allocations"
  | "startup"
  | "notifications"
  | "activity"
  | "settings"
  | "transfers"
  | "webhooks"
  | "history"

/// The administrative permissions that open tabs beyond the server grant.
export type TabAdmin = {
  /// Holds `server update`, `server delete`, or `server power`.
  canAdmin: boolean
  /// Holds `server update`, which opens install state, limits, and logs.
  canUpdateServers: boolean
  /// Holds `backup list` or `backup create`.
  canManageBackups: boolean
  /// Holds `log list`, which the webhook endpoints require.
  canWebhooks: boolean
}

/// The tabs the caller may open on a server.
///
/// A tab is listed only when the caller holds a permission the backend would
/// accept for the tab's reads, so the screen never offers a panel that can only
/// answer with a refusal.
export function visibleServerTabs(
  access: ServerAccess,
  admin: TabAdmin,
): ReadonlySet<ServerTab> {
  const tabs = new Set<ServerTab>(["overview", "notifications", "history"])
  const add = (tab: ServerTab, allowed: boolean) => {
    if (allowed) {
      tabs.add(tab)
    }
  }

  add("console", access.can("websocket.connect"))
  add("lifecycle", access.fullAccess || access.can("settings.reinstall"))
  add("volumes", access.fullAccess)
  add("backups", access.can("backup.read") || admin.canManageBackups)
  add("firewall", access.fullAccess)
  add("configuration", access.fullAccess)
  add("containers", access.can("control.start"))
  add(
    "tools",
    access.canAny([
      "file.read",
      "file.sftp",
      "control.console",
      "control.start",
    ]),
  )
  add("console-settings", access.fullAccess)
  add("subusers", access.can("user.read"))
  add("schedules", access.can("schedule.read"))
  add("databases", access.can("database.read"))
  add("mounts", access.can("mount.read"))
  add("allocations", access.can("allocation.read"))
  add("startup", access.can("startup.read"))
  add("activity", access.can("activity.read"))
  add(
    "settings",
    access.canAny(["settings.rename", "settings.description"]) ||
      admin.canUpdateServers,
  )
  add("transfers", admin.canAdmin)
  add("webhooks", admin.canWebhooks)

  return tabs
}
