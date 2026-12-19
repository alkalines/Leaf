import { Link, useRouterState } from "@tanstack/react-router"
import { cn } from "cn"
import {
  Activity,
  Archive,
  ArrowLeft,
  Boxes,
  Building2,
  ChevronDown,
  Container,
  Cpu,
  CreditCard,
  Database,
  Egg,
  FolderInput,
  HardDrive,
  HeartPulse,
  KeyRound,
  LayoutGrid,
  ListChecks,
  Monitor,
  Network,
  Package,
  Plug,
  Puzzle,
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
  hasPermission,
  visibleCategories,
  visibleRootSections,
} from "@/components/admin/permissions"
import { UserButton } from "@/components/auth/user/user-button"
import { useSession } from "@/features/sessions/hooks"
import { BrandingFooter, Brandmark, useBranding } from "@/lib/branding"
import { useExtensionPoints } from "@/lib/extensions"
import { RenderHook } from "@/lib/render-hooks"

const sectionIcons: Record<AdminSection["key"], typeof Shield> = {
  network: Network,
  firewall: Shield,
  storage: HardDrive,
  nodes: Cpu,
  backups: Archive,
  databases: Database,
  mounts: FolderInput,
  monitoring: Activity,
  operations: ListChecks,
  activity: Activity,
  health: HeartPulse,
  logs: ScrollText,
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
  "access-controls": KeyRound,
  extensions: Puzzle,
  "billing-invoices": Receipt,
  "billing-expenses": Wallet,
  "billing-products": Package,
  "billing-payment-gateways": CreditCard,
  "billing-integrations": Plug,
  "audit-logs": ScrollText,
}

const categoryIcons: Record<AdminCategory["key"], typeof Shield> = {
  infrastructure: Server,
  monitoring: Activity,
  servers: Boxes,
  directory: Users,
  settings: Settings,
  billing: CreditCard,
}

const subnavClass =
  "flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

/// The dedicated administration shell: it replaces the normal sidebar and
/// organization switcher with category-based admin navigation, keeps the brand
/// link as the administration home, and places the link back to the normal
/// dashboard directly below the brand link.
export function AdminShell({ children }: { children: ReactNode }) {
  const session = useSession()
  const { branding } = useBranding()
  const { adminScreens } = useExtensionPoints()
  const categories = session.data ? visibleCategories(session.data) : []
  const rootSections = session.data ? visibleRootSections(session.data) : []
  const screens = adminScreens.filter(
    (screen) =>
      !screen.required_permission ||
      (session.data
        ? hasPermission(session.data, screen.required_permission)
        : false),
  )
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  })
  const activeCategory = categories.find((category) =>
    category.sections.some(
      (section) =>
        pathname === section.to || pathname.startsWith(`${section.to}/`),
    ),
  )
  const [openCategories, setOpenCategories] = useState<Record<string, boolean>>(
    () => (activeCategory ? { [activeCategory.key]: true } : {}),
  )

  // Navigating to a section opens its category without collapsing the others
  // the administrator already opened.
  useEffect(() => {
    if (!activeCategory) return

    setOpenCategories((previous) =>
      previous[activeCategory.key]
        ? previous
        : { ...previous, [activeCategory.key]: true },
    )
  }, [activeCategory])

  function toggle(category: AdminCategory) {
    setOpenCategories((previous) => ({
      ...previous,
      [category.key]: !previous[category.key],
    }))
  }

  return (
    <div className="flex min-h-dvh flex-col bg-background md:flex-row">
      <aside className="sticky top-0 z-30 flex shrink-0 flex-col gap-2 border-b bg-sidebar p-2 text-sidebar-foreground md:h-dvh md:w-64 md:border-r md:border-b-0 md:p-3">
        <Link
          to="/admin"
          className="mb-1 flex items-center gap-2 px-2 py-1 text-sm font-semibold"
        >
          <Brandmark className="truncate" />
          <span className="ml-auto text-xs text-muted-foreground">Admin</span>
        </Link>

        <Link to="/" className={subnavClass}>
          <ArrowLeft className="size-4" />
          Back to dashboard
        </Link>

        <nav
          aria-label="Administration"
          className="no-scrollbar flex items-center gap-1 overflow-x-auto md:min-h-0 md:flex-1 md:flex-col md:items-stretch md:overflow-x-hidden md:overflow-y-auto"
        >
          {categories.map((category) => {
            const CategoryIcon = categoryIcons[category.key]
            const open = Boolean(openCategories[category.key])
            const listId = `admin-category-${category.key}`

            return (
              <div key={category.key} className="flex flex-col gap-0.5">
                <button
                  type="button"
                  aria-expanded={open}
                  aria-controls={listId}
                  onClick={() => toggle(category)}
                  className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                >
                  <CategoryIcon className="size-4" />
                  <span className="whitespace-nowrap">{category.label}</span>
                  <ChevronDown
                    className={cn(
                      "ml-auto size-3.5 transition-transform",
                      open && "rotate-180",
                    )}
                  />
                </button>
                {open ? (
                  <div
                    id={listId}
                    className="ml-3 flex flex-col gap-0.5 border-l pl-2"
                  >
                    {category.sections.map((section) => {
                      const SectionIcon = sectionIcons[section.key]
                      return (
                        <Link
                          key={section.key}
                          to={section.to}
                          className={subnavClass}
                        >
                          <SectionIcon className="size-4" />
                          {section.label}
                        </Link>
                      )
                    })}
                  </div>
                ) : null}
              </div>
            )
          })}

          {rootSections.length > 0 ? (
            <div className="flex flex-col gap-0.5 border-t pt-2 md:mt-2">
              {rootSections.map((section) => {
                const SectionIcon = sectionIcons[section.key]
                return (
                  <Link
                    key={section.key}
                    to={section.to}
                    className={subnavClass}
                  >
                    <SectionIcon className="size-4" />
                    {section.label}
                  </Link>
                )
              })}
            </div>
          ) : null}

          {screens.length > 0 ? (
            <div className="flex flex-col gap-0.5 border-t pt-2 md:mt-2">
              {screens.map((screen) => (
                <Link key={screen.id} to={screen.route} className={subnavClass}>
                  <Puzzle className="size-4" />
                  {screen.title}
                </Link>
              ))}
            </div>
          ) : null}
        </nav>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-14 shrink-0 items-center justify-between gap-3 border-b bg-background px-4">
          <div className="flex min-w-0 items-center gap-3">
            <span className="truncate text-sm text-muted-foreground">
              Administration
            </span>
            <RenderHook position="header-widgets" />
          </div>
          <div className="flex items-center gap-2">
            <RenderHook position="header-actions" />
            <UserButton inAdmin />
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
