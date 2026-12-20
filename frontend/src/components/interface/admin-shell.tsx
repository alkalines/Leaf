import { useRouterState } from "@tanstack/react-router"
import { cn } from "cn"
import {
  Activity,
  Archive,
  ArrowLeft,
  Boxes,
  Building2,
  Container,
  Cpu,
  CreditCard,
  Database,
  Egg,
  HardDrive,
  HeartPulse,
  KeyRound,
  LayoutGrid,
  Mail,
  Gauge,
  Monitor,
  Network,
  Package,
  Plug,
  Receipt,
  ScrollText,
  Server,
  Settings,
  Shield,
  Users,
  Wallet,
  Webhook,
} from "lucide-react"
import { type ReactNode, useEffect, useState } from "react"
import {
  type AdminCategory,
  type AdminSection,
  visibleCategories,
} from "@/components/admin/permissions"
import { AccountMenu } from "@/components/auth/user/account-menu"
import { AdminSearch } from "@/components/interface/admin-search"
import {
  Sidebar,
  SidebarBrand,
  SidebarFooter,
  SidebarGroup,
  SidebarLink,
  SidebarNav,
} from "@/components/interface/sidebar"
import { useSession } from "@/features/sessions/hooks"
import { BrandingFooter, useBranding } from "@/lib/branding"

const sectionIcons: Record<AdminSection["key"], typeof Shield> = {
  network: Network,
  firewall: Shield,
  storage: HardDrive,
  nodes: Cpu,
  backups: Archive,
  databases: Database,
  monitoring: Activity,
  "activity-logs": ScrollText,
  health: HeartPulse,
  webhooks: Webhook,
  vms: Server,
  containers: Container,
  eggs: Egg,
  "operating-systems": Monitor,
  users: Users,
  organizations: Building2,
  "panel-settings": Settings,
  "virtualization-settings": LayoutGrid,
  "container-settings": Container,
  "limits-security": Gauge,
  "api-credentials": KeyRound,
  "access-controls": KeyRound,
  "backup-settings": Archive,
  authentication: KeyRound,
  mail: Mail,
  "billing-invoices": Receipt,
  "billing-expenses": Wallet,
  "billing-products": Package,
  "billing-payment-gateways": CreditCard,
  "billing-integrations": Plug,
}

const categoryIcons: Record<AdminCategory["key"], typeof Shield> = {
  infrastructure: Server,
  monitoring: Activity,
  servers: Boxes,
  directory: Users,
  settings: Settings,
  billing: CreditCard,
}

/// The dedicated administration shell: it replaces the normal sidebar and
/// organization switcher with category-based admin navigation, keeps the brand
/// link as the administration home, places the link back to the normal
/// dashboard directly below the brand link, and keeps the account menu at the
/// bottom of the sidebar.
export function AdminShell({ children }: { children: ReactNode }) {
  const session = useSession()
  const { branding } = useBranding()
  const categories = session.data ? visibleCategories(session.data) : []
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  })
  const activeCategoryKey = categories.find((category) =>
    category.sections.some(
      (section) =>
        pathname === section.to || pathname.startsWith(`${section.to}/`),
    ),
  )?.key
  const [openCategories, setOpenCategories] = useState<Record<string, boolean>>(
    () => (activeCategoryKey ? { [activeCategoryKey]: true } : {}),
  )

  // Navigating to a section opens its category without collapsing the others
  // the administrator already opened. Keying the effect by category and path
  // keeps a manual collapse from being reopened until the next navigation.
  useEffect(() => {
    if (!activeCategoryKey || !pathname) return

    setOpenCategories((previous) =>
      previous[activeCategoryKey]
        ? previous
        : { ...previous, [activeCategoryKey]: true },
    )
  }, [activeCategoryKey, pathname])

  function toggle(category: AdminCategory) {
    setOpenCategories((previous) => ({
      ...previous,
      [category.key]: !previous[category.key],
    }))
  }

  return (
    <div className="flex min-h-dvh flex-col bg-background md:flex-row">
      <Sidebar width="wide">
        <SidebarBrand to="/admin" label="Admin" />

        <SidebarLink to="/" icon={ArrowLeft}>
          Back to dashboard
        </SidebarLink>

        <AdminSearch />

        <SidebarNav label="Administration" variant="fill">
          {categories.map((category) => {
            const open = Boolean(openCategories[category.key])

            return (
              <SidebarGroup
                key={category.key}
                label={category.label}
                icon={categoryIcons[category.key]}
                open={open}
                onToggle={() => toggle(category)}
                controlsId={`admin-category-${category.key}`}
              >
                {category.sections.map((section) => (
                  <SidebarLink
                    key={section.key}
                    to={section.to}
                    activeOptions={{ exact: true }}
                    icon={sectionIcons[section.key]}
                  >
                    {section.label}
                  </SidebarLink>
                ))}
              </SidebarGroup>
            )
          })}
        </SidebarNav>

        <SidebarFooter>
          <AccountMenu />
        </SidebarFooter>
      </Sidebar>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-14 shrink-0 items-center gap-3 border-b bg-background px-4">
          <div className="flex min-w-0 items-center gap-3">
            <span className="truncate text-sm text-muted-foreground">
              Administration
            </span>
          </div>
        </header>

        <main className="min-w-0 flex-1 p-4 sm:p-6 lg:p-8">
          <div
            className={cn(
              "mx-auto flex w-full flex-col gap-6",
              branding.display_width === "wide"
                ? "max-w-screen-2xl"
                : "max-w-6xl",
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
