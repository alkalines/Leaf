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
