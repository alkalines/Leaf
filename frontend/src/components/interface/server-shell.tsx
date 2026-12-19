import { Link } from "@tanstack/react-router"
import {
  Activity,
  Archive,
  ArrowLeft,
  HardDrive,
  LifeBuoy,
  Monitor,
  ScrollText,
  Settings2,
  Shield,
  Users,
} from "lucide-react"
import type { ReactNode } from "react"
import { OrganizationSwitcher } from "@/components/auth/organization/organization-switcher"
import { UserButton } from "@/components/auth/user/user-button"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { useServer } from "@/features/servers/detail/server"
import { ServerPowerActions } from "@/features/servers/power-actions"
import { SidebarUsage } from "@/features/servers/sidebar-usage"
import { BrandingFooter, Brandmark } from "@/lib/branding"

const navClass =
  "flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

/// The shell for server detail routes: a server-scoped sidebar whose pages
/// follow the server's kind, with power controls and live usage under the
/// server name and the organization switcher at the bottom.
export function ServerShell({
  serverId,
  children,
}: {
  serverId: string
  children: ReactNode
}) {
  const server = useServer(serverId)
  const detail = server.data
  const backTo =
    detail?.kind === "container" ? "/servers/containers" : "/servers/vms"
  const kindPage =
    detail?.kind === "vm"
      ? ({
          to: "/servers/$serverId/rescue",
          label: "Rescue",
          icon: LifeBuoy,
        } as const)
      : null
  const pages = [
    {
      to: "/servers/$serverId",
      label: "Console",
      icon: Monitor,
      exact: true,
    },
    {
      to: "/servers/$serverId/monitoring",
      label: "Monitoring",
      icon: Activity,
      exact: false,
    },
    {
      to: "/servers/$serverId/activity",
      label: "Activity Log",
      icon: ScrollText,
      exact: false,
    },
    {
      to: "/servers/$serverId/firewall",
      label: "Firewall",
      icon: Shield,
      exact: false,
    },
    {
      to: "/servers/$serverId/access-control",
      label: "Access Control",
      icon: Users,
      exact: false,
    },
    {
      to: "/servers/$serverId/storage",
      label: "Volumes & Disks",
      icon: HardDrive,
      exact: false,
    },
    {
      to: "/servers/$serverId/backups",
      label: "Backups",
      icon: Archive,
      exact: false,
    },
    {
      to: "/servers/$serverId/settings",
      label: "Server settings",
      icon: Settings2,
      exact: false,
    },
  ] as const

  return (
    <div className="flex min-h-dvh flex-col bg-background md:flex-row">
      <aside className="sticky top-0 z-30 flex shrink-0 flex-col gap-2 border-b bg-sidebar p-2 text-sidebar-foreground md:h-dvh md:w-64 md:border-r md:border-b-0 md:p-3">
        <Link
          to="/"
          className="mb-1 flex items-center gap-2 px-2 py-1 text-sm font-semibold"
        >
          <Brandmark className="truncate" />
        </Link>

        <Link to={backTo} className={navClass}>
          <ArrowLeft className="size-4" />
          Back to servers
        </Link>

        {detail ? (
          <div className="flex flex-col gap-2">
            <div className="flex items-center gap-2 px-2 py-1 text-sm font-medium">
              <span className="truncate">{detail.name}</span>
              <Badge variant={serverStatusTone(detail.status)}>
                {detail.status}
              </Badge>
            </div>
            <ServerPowerActions server={detail} className="w-full" />
            <SidebarUsage serverId={serverId} />
          </div>
        ) : null}

        {detail ? (
          <nav
            aria-label="Server"
            className="no-scrollbar flex items-center gap-1 overflow-x-auto md:flex-col md:items-stretch md:overflow-visible"
          >
            {pages.map((page) => {
              const Icon = page.icon
              return (
                <Link
                  key={page.to}
                  to={page.to}
                  params={{ serverId }}
                  activeOptions={{ exact: page.exact }}
                  className={navClass}
                >
                  <Icon className="size-4" />
                  {page.label}
                </Link>
              )
            })}
            {kindPage ? (
              <Link to={kindPage.to} params={{ serverId }} className={navClass}>
                <kindPage.icon className="size-4" />
                {kindPage.label}
              </Link>
            ) : null}
          </nav>
        ) : null}

        <div className="mt-auto border-t pt-2">
          <OrganizationSwitcher />
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-14 shrink-0 items-center justify-end gap-2 border-b bg-background px-4">
          <UserButton />
        </header>

        <main className="min-w-0 flex-1 p-4 sm:p-6 lg:p-8">
          <div className="mx-auto flex w-full max-w-6xl flex-col gap-6">
            {children}
          </div>
        </main>
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
      </div>
    </div>
  )
}
