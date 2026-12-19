import { Link, useRouterState } from "@tanstack/react-router"
import { cn } from "cn"
import {
  Activity,
  Archive,
  ArrowLeft,
  Boxes,
  Building2,
  ChevronDown,
  Cpu,
  Database,
  Egg,
  FolderInput,
  Globe,
  HardDrive,
  HeartPulse,
  Image,
  KeyRound,
  LayoutGrid,
  Network,
  Puzzle,
  ScrollText,
  Server,
  Settings,
  Shield,
  Users,
  Webhook,
} from "lucide-react"
import { type ReactNode, useEffect, useState } from "react"
import {
  type AdminCategory,
  type AdminSection,
  hasPermission,
  visibleCategories,
} from "@/components/admin/permissions"
import { UserButton } from "@/components/auth/user/user-button"
import { buttonVariants } from "@/components/ui/button"
import { useSession } from "@/features/sessions/hooks"
import { BrandingFooter, Brandmark, useBranding } from "@/lib/branding"
import { useExtensionPoints } from "@/lib/extensions"
import { useTranslation } from "@/lib/i18n"
import { RenderHook } from "@/lib/render-hooks"

const sectionIcons: Record<AdminSection["key"], typeof Shield> = {
  nodes: Cpu,
  users: Users,
  access: KeyRound,
  organizations: Building2,
  servers: Server,
  settings: Settings,
  "media-templates": Image,
  "media-isos": Image,
  "media-groups": Image,
  storage: HardDrive,
  network: Network,
  dns: Globe,
  firewall: Shield,
  backups: Archive,
  eggs: Egg,
  mounts: FolderInput,
  databases: Database,
  operations: Activity,
  activity: Activity,
  webhooks: Webhook,
  logs: ScrollText,
  health: HeartPulse,
  "audit-logs": ScrollText,
  clustering: Boxes,
  platform: LayoutGrid,
  panel: Settings,
  extensions: Puzzle,
}

const categoryIcons: Record<AdminCategory["key"], typeof Shield> = {
  infrastructure: Server,
  access: Users,
  operations: Activity,
  media: Image,
  system: Settings,
}

const subnavClass =
  "flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

/// The dedicated administration shell: it replaces the normal sidebar and
/// organization switcher with category-based admin navigation, keeps the brand
/// link as the administration home, and offers a sidebar link back to the
/// normal dashboard.
export function AdminShell({ children }: { children: ReactNode }) {
  const session = useSession()
  const { t } = useTranslation()
  const { branding } = useBranding()
  const { adminScreens } = useExtensionPoints()
  const categories = session.data ? visibleCategories(session.data) : []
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
          <span className="ml-auto rounded-md bg-muted px-1.5 py-0.5 text-[0.65rem] font-medium tracking-wide text-muted-foreground uppercase">
            {t("shell.admin.badge")}
          </span>
        </Link>

        <nav
          aria-label={t("shell.admin.title")}
          className="no-scrollbar flex items-center gap-1 overflow-x-auto md:flex-col md:items-stretch md:overflow-visible"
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
                  <span className="whitespace-nowrap">
                    {t(category.labelKey)}
                  </span>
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
                          {t(section.labelKey)}
                        </Link>
                      )
                    })}
                  </div>
                ) : null}
              </div>
            )
          })}

          {screens.length > 0 ? (
            <div className="flex flex-col gap-0.5">
              {screens.map((screen) => (
                <Link key={screen.id} to={screen.route} className={subnavClass}>
                  <Puzzle className="size-4" />
                  {screen.title}
                </Link>
              ))}
            </div>
          ) : null}
        </nav>

        <div className="mt-auto border-t pt-2">
          <Link
            to="/"
            className={cn(
              buttonVariants({ variant: "outline", size: "sm" }),
              "w-full justify-start",
            )}
          >
            <ArrowLeft />
            {t("shell.admin.back")}
          </Link>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="sticky top-0 z-20 flex h-14 shrink-0 items-center justify-between gap-3 border-b bg-background/95 px-4 backdrop-blur">
          <div className="flex min-w-0 items-center gap-3">
            <span className="truncate text-sm text-muted-foreground">
              {t("shell.admin.title")}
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
