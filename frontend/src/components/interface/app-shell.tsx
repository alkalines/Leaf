import { Link } from "@tanstack/react-router"
import { cn } from "cn"
import { Server, Settings } from "lucide-react"
import type { ReactNode } from "react"
import { OrganizationSwitcher } from "@/components/auth/organization/organization-switcher"
import { UserButton } from "@/components/auth/user/user-button"
import { BrandingFooter, Brandmark, useBranding } from "@/lib/branding"
import { useTranslation } from "@/lib/i18n"
import { RenderHook } from "@/lib/render-hooks"

const navClass =
  "flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm whitespace-nowrap text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

/// The authenticated shell used outside the administration area: a sidebar
/// with the brand home link, primary navigation and the organization switcher
/// at the bottom, or the same navigation along the top when the installation
/// selects the top layout. The content width follows the display width
/// setting.
export function AppShell({ children }: { children: ReactNode }) {
  const { t } = useTranslation()
  const { branding } = useBranding()
  const wide = branding.display_width === "wide"
  const topNavigation = branding.navigation_layout === "top"
  const contentClass = cn(
    "mx-auto flex w-full flex-col gap-6",
    wide ? "max-w-screen-2xl" : "max-w-6xl",
  )

  const navigation = (
    <nav
      aria-label={t("shell.nav.label")}
      className={cn(
        "no-scrollbar flex items-center gap-1 overflow-x-auto",
        !topNavigation && "md:flex-col md:items-stretch md:overflow-visible",
      )}
    >
      <Link to="/servers" className={navClass}>
        <Server className="size-4" />
        {t("shell.nav.servers")}
      </Link>
      <Link to="/settings/account" className={navClass}>
        <Settings className="size-4" />
        {t("shell.nav.settings")}
      </Link>
    </nav>
  )

  if (topNavigation) {
    return (
      <div
        className="flex min-h-dvh flex-col bg-background"
        data-display-width={branding.display_width}
        data-navigation-layout={branding.navigation_layout}
      >
        <header className="sticky top-0 z-30 flex shrink-0 items-center gap-3 border-b bg-background/95 px-4 py-2 backdrop-blur">
          <Link
            to="/"
            className="flex shrink-0 items-center gap-2 px-1 text-sm font-semibold"
          >
            <Brandmark className="truncate" />
          </Link>
          {navigation}
          <div className="ml-auto flex shrink-0 items-center gap-2">
            <OrganizationSwitcher />
            <RenderHook position="header-widgets" />
            <RenderHook position="header-actions" />
            <UserButton />
          </div>
        </header>

        <main
          className="min-w-0 flex-1 p-4 sm:p-6 lg:p-8"
          data-display-width={branding.display_width}
        >
          <div className={contentClass}>
            <RenderHook position="page-components" />
            {children}
          </div>
        </main>
        <RenderHook position="footer-start" />
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
        <RenderHook position="footer-end" />
      </div>
    )
  }

  return (
    <div
      className="flex min-h-dvh flex-col bg-background md:flex-row"
      data-display-width={branding.display_width}
      data-navigation-layout={branding.navigation_layout}
    >
      <aside className="sticky top-0 z-30 flex shrink-0 flex-col gap-2 border-b bg-sidebar p-2 text-sidebar-foreground md:h-dvh md:w-60 md:border-r md:border-b-0 md:p-3">
        <Link
          to="/"
          className="mb-1 flex items-center gap-2 px-2 py-1 text-sm font-semibold"
        >
          <Brandmark className="truncate" />
        </Link>

        {navigation}

        <div className="mt-auto border-t pt-2">
          <OrganizationSwitcher />
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-14 shrink-0 items-center justify-between gap-2 border-b bg-background/95 px-4 backdrop-blur">
          <div className="flex min-w-0 items-center gap-2">
            <RenderHook position="header-widgets" />
          </div>
          <div className="flex items-center gap-2">
            <RenderHook position="header-actions" />
            <UserButton />
          </div>
        </header>

        <main
          className="min-w-0 flex-1 p-4 sm:p-6 lg:p-8"
          data-display-width={branding.display_width}
        >
          <div className={contentClass}>
            <RenderHook position="page-components" />
            {children}
          </div>
        </main>
        <RenderHook position="footer-start" />
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
        <RenderHook position="footer-end" />
      </div>
    </div>
  )
}
