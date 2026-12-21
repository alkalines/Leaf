import {
  Activity,
  Archive,
  ArrowLeft,
  CalendarClock,
  Database,
  Disc3,
  Files,
  HardDrive,
  LifeBuoy,
  Monitor,
  Network,
  Rocket,
  ScrollText,
  Settings2,
  Users,
} from "lucide-react"
import type { ServerView } from "@/client"
import { hasAnyPermission, hasPermission } from "@/components/admin/permissions"
import { ErrorText } from "@/components/interface/primitives"
import {
  SidebarHeading,
  SidebarLink,
  SidebarNav,
  SidebarSection,
} from "@/components/interface/sidebar"
import { StatusBadge, serverStatusTone } from "@/components/ui/badge"
import { useSession } from "@/features/sessions/hooks"
import type { ServerAccess } from "./access"
import { ServerPowerActions } from "./power-actions"
import { SidebarUsage } from "./sidebar-usage"

/// The server-scoped sidebar content: the link back to the server's kind list,
/// the server identity with power controls and live usage, and the page links
/// filtered by kind and the caller's server access.
export function ServerSidebar({
  serverId,
  server,
  access,
}: {
  serverId: string
  server: ServerView | undefined
  access: ServerAccess | undefined
}) {
  const session = useSession()
  const account = session.data
  const canManageBackups = account
    ? hasAnyPermission(account, ["backup list", "backup create"])
    : false
  const canUpdateServers = account
    ? hasPermission(account, "server update")
    : false

  const backTo =
    server?.kind === "container" ? "/servers/containers" : "/servers/vms"
  const pages = [
    {
      to: "/servers/$serverId",
      label: "Console",
      icon: Monitor,
      exact: true,
      allowed: access?.can("websocket.connect") ?? false,
    },
    {
      to: "/servers/$serverId/monitoring",
      label: "Monitoring",
      icon: Activity,
      exact: false,
      allowed: true,
    },
    {
      to: "/servers/$serverId/activity",
      label: "Activity Log",
      icon: ScrollText,
      exact: false,
      allowed: access?.can("activity.read") ?? false,
    },
    {
      to: "/servers/$serverId/network",
      label: "Network",
      icon: Network,
      exact: false,
      allowed:
        server?.kind !== "vm" &&
        ((access?.fullAccess ?? false) ||
          (access?.can("allocation.read") ?? false)),
    },
    {
      to: "/servers/$serverId/access-control",
      label: "Access Control",
      icon: Users,
      exact: false,
      allowed: access?.can("user.read") ?? false,
    },
    {
      to: "/servers/$serverId/files",
      label: "Files",
      icon: Files,
      exact: false,
      allowed: access?.can("file.read") ?? false,
    },
    {
      to: "/servers/$serverId/schedules",
      label: "Schedules",
      icon: CalendarClock,
      exact: false,
      allowed: access?.can("schedule.read") ?? false,
    },
    {
      to: "/servers/$serverId/databases",
      label: "Databases",
      icon: Database,
      exact: false,
      allowed: server?.kind !== "vm" && (access?.can("database.read") ?? false),
    },
    {
      to: "/servers/$serverId/startup",
      label: "Startup",
      icon: Rocket,
      exact: false,
      allowed: server?.kind !== "vm" && (access?.can("startup.read") ?? false),
    },

    {
      to: "/servers/$serverId/storage",
      label: "Volumes & Disks",
      icon: HardDrive,
      exact: false,
      allowed:
        (access?.fullAccess ?? false) || (access?.can("mount.read") ?? false),
    },
    {
      to: "/servers/$serverId/backups",
      label: "Backups",
      icon: Archive,
      exact: false,
      allowed: (access?.can("backup.read") ?? false) || canManageBackups,
    },
    {
      to: "/servers/$serverId/os",
      label: "Operating system",
      icon: Disc3,
      exact: false,
      allowed:
        server?.kind === "vm" &&
        ((access?.fullAccess ?? false) ||
          (access?.can("settings.reinstall") ?? false)),
    },
    {
      to: "/servers/$serverId/settings",
      label: "Server settings",
      icon: Settings2,
      exact: false,
      allowed:
        (access?.canAny(["settings.rename", "settings.description"]) ??
          false) ||
        canUpdateServers,
    },
    {
      to: "/servers/$serverId/rescue",
      label: "Rescue",
      icon: LifeBuoy,
      exact: false,
      allowed: server?.kind === "vm" && (access?.fullAccess ?? false),
    },
  ] as const

  return (
    <>
      <SidebarLink to={backTo} icon={ArrowLeft}>
        Back to servers
      </SidebarLink>

      {server ? (
        <SidebarSection>
          <SidebarHeading title={server.name}>
            <StatusBadge tone={serverStatusTone(server.status)}>
              {server.status}
            </StatusBadge>
          </SidebarHeading>
          {server.error_reason ? (
            <ErrorText className="px-2 text-xs">
              {server.error_reason}
            </ErrorText>
          ) : null}
          <ServerPowerActions server={server} className="w-full" />
          <SidebarUsage serverId={serverId} />
        </SidebarSection>
      ) : null}

      {server && access ? (
        <SidebarNav label="Server">
          {pages
            .filter((page) => page.allowed)
            .map((page) => (
              <SidebarLink
                key={page.to}
                to={page.to}
                params={{ serverId }}
                activeOptions={{ exact: page.exact }}
                icon={page.icon}
              >
                {page.label}
              </SidebarLink>
            ))}
        </SidebarNav>
      ) : null}
    </>
  )
}
