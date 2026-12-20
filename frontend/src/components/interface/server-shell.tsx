import { useRouterState } from "@tanstack/react-router"
import { cn } from "cn"
import type { ReactNode } from "react"
import { OrganizationSwitcher } from "@/components/auth/organization/organization-switcher"
import {
  Sidebar,
  SidebarBrand,
  SidebarFooter,
} from "@/components/interface/sidebar"
import { useServerAccessQuery } from "@/features/servers/access"
import { useServer } from "@/features/servers/detail/server"
import { ServerSidebar } from "@/features/servers/server-sidebar"
import { BrandingFooter } from "@/lib/branding"

/// The shell for server detail routes: a server-scoped sidebar whose pages
/// follow the server's kind and the caller's server access, with power controls
/// and live usage under the server name and the single account and
/// organization menu at the bottom.
export function ServerShell({
  serverId,
  children,
}: {
  serverId: string
  children: ReactNode
}) {
  const server = useServer(serverId)
  const access = useServerAccessQuery(serverId)
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  })
  const consoleRoute = pathname === `/servers/${serverId}`

  return (
    <div className="flex min-h-dvh flex-col bg-background md:flex-row">
      <Sidebar width="wide">
        <SidebarBrand to="/" />

        <ServerSidebar
          serverId={serverId}
          server={server.data}
          access={access.data}
        />

        <SidebarFooter>
          <OrganizationSwitcher />
        </SidebarFooter>
      </Sidebar>

      <div className="flex min-w-0 flex-1 flex-col">
        <main className="flex min-w-0 flex-1 flex-col p-4 sm:p-6 lg:p-8">
          <div
            className={cn(
              "mx-auto flex w-full flex-1 flex-col gap-6",
              consoleRoute ? "max-w-none" : "max-w-6xl",
            )}
          >
            {children}
          </div>
        </main>
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
      </div>
    </div>
  )
}
