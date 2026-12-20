import { useRouterState } from "@tanstack/react-router"
import { cn } from "cn"
import { Container, Monitor, Server, Settings } from "lucide-react"
import { type ReactNode, useEffect, useState } from "react"
import { OrganizationSwitcher } from "@/components/auth/organization/organization-switcher"
import {
  Sidebar,
  SidebarBrand,
  SidebarFooter,
  SidebarGroup,
  SidebarLink,
  SidebarNav,
} from "@/components/interface/sidebar"
import { BrandingFooter, BrandLink, useBranding } from "@/lib/branding"

/// The authenticated shell used outside the administration area: a sidebar
/// with the brand home link, primary navigation and the single account and
/// organization menu at the bottom, or the same navigation along the top when
/// the installation selects the top layout. The content width follows the
/// display width setting.
export function AppShell({ children }: { children: ReactNode }) {
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  })
  const inServers = pathname === "/servers" || pathname.startsWith("/servers/")
  const [serversOpen, setServersOpen] = useState(inServers)
  const { branding } = useBranding()
  const wide = branding.display_width === "wide"
  const topNavigation = branding.navigation_layout === "top"
  const contentClass = cn(
    "mx-auto flex w-full flex-col gap-6",
    wide ? "max-w-screen-2xl" : "max-w-6xl",
  )

  // Navigating into a server list opens the category without collapsing the
  // other choices the user already made.
  useEffect(() => {
    if (inServers) {
      setServersOpen(true)
    }
  }, [inServers])

  const navigation = (
    <SidebarNav label="Main" variant={topNavigation ? "top" : "sidebar"}>
      <SidebarGroup
        label="Servers"
        icon={Server}
        open={serversOpen}
        onToggle={() => setServersOpen(!serversOpen)}
        controlsId="main-servers"
      >
        <SidebarLink to="/servers/vms" icon={Monitor}>
          Virtual machines
        </SidebarLink>
        <SidebarLink to="/servers/containers" icon={Container}>
          Containers
        </SidebarLink>
      </SidebarGroup>
      <SidebarLink to="/settings/account" icon={Settings}>
        Settings
      </SidebarLink>
    </SidebarNav>
  )

  if (topNavigation) {
    return (
      <div
        className="flex min-h-dvh flex-col bg-background"
        data-display-width={branding.display_width}
        data-navigation-layout={branding.navigation_layout}
      >
        <header className="sticky top-0 z-30 flex shrink-0 items-center gap-3 border-b bg-background px-4 py-2">
          <BrandLink to="/" className="shrink-0 px-1" />
          {navigation}
          <div className="ml-auto flex shrink-0 items-center gap-2">
            <OrganizationSwitcher />
          </div>
        </header>

        <main
          className="min-w-0 flex-1 p-4 sm:p-6 lg:p-8"
          data-display-width={branding.display_width}
        >
          <div className={contentClass}>{children}</div>
        </main>
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
      </div>
    )
  }

  return (
    <div
      className="flex min-h-dvh flex-col bg-background md:flex-row"
      data-display-width={branding.display_width}
      data-navigation-layout={branding.navigation_layout}
    >
      <Sidebar>
        <SidebarBrand to="/" />

        {navigation}

        <SidebarFooter>
          <OrganizationSwitcher />
        </SidebarFooter>
      </Sidebar>

      <div className="flex min-w-0 flex-1 flex-col">
        <main
          className="min-w-0 flex-1 p-4 sm:p-6 lg:p-8"
          data-display-width={branding.display_width}
        >
          <div className={contentClass}>{children}</div>
        </main>
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
      </div>
    </div>
  )
}
