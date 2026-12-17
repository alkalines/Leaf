import { createFileRoute, Link, Outlet } from "@tanstack/react-router"
import {
  Activity,
  Archive,
  Boxes,
  Building2,
  Cpu,
  Globe,
  HardDrive,
  Image,
  KeyRound,
  LayoutDashboard,
  LayoutGrid,
  Network,
  Server,
  Settings,
  Shield,
  Users,
} from "lucide-react"

import {
  type AdminSection,
  canAccessAdmin,
  visibleSections,
} from "@/components/admin/permissions"
import { UserButton } from "@/components/auth/user/user-button"
import { requireSession } from "@/features/sessions/guard"
import { useSession } from "@/features/sessions/hooks"
import { BrandingFooter, Brandmark } from "@/lib/branding"

/// The authenticated area. The guard runs once, before the layout renders, so
/// no page has to remember to check.
export const Route = createFileRoute("/_app")({
  beforeLoad: async ({ context, location }) => {
    const session = await requireSession(context.queryClient, location.pathname)

    return { session }
  },
  component: AppLayout,
})

const navClass =
  "flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm whitespace-nowrap text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"

const adminIcons: Record<AdminSection["key"], typeof Shield> = {
  nodes: Cpu,
  users: Users,
  access: KeyRound,
  organizations: Building2,
  servers: Server,
  settings: Settings,
  media: Image,
  storage: HardDrive,
  network: Network,
  dns: Globe,
  firewall: Shield,
  backups: Archive,
  operations: Activity,
  clustering: Boxes,
  platform: LayoutGrid,
  panel: Settings,
}

function AppLayout() {
  const session = useSession()
  const account = session.data
  const adminSections = account ? visibleSections(account) : []
  const showAdmin = account ? canAccessAdmin(account) : false

  return (
    <div className="flex min-h-dvh flex-col sm:flex-row">
      {/* One nav, laid out along the top on a phone and down the side on a
          wider screen: a second copy for small screens would double every link
          in the accessible tree. */}
      <aside className="sticky top-0 z-30 flex shrink-0 flex-col gap-2 border-b bg-background p-2 sm:h-dvh sm:w-56 sm:border-r sm:border-b-0 sm:p-3">
        <div className="flex items-center justify-between gap-2 sm:flex-col sm:items-stretch sm:gap-1">
          <Link
            to="/"
            className="mb-2 hidden items-center gap-2 px-2 py-1 text-sm font-semibold sm:flex"
          >
            <Brandmark className="truncate" />
          </Link>

          <div className="sm:hidden">
            <UserButton size="icon" align="end" side="bottom" />
          </div>
        </div>

        <nav
          aria-label="Main"
          className="no-scrollbar flex items-center gap-1 overflow-x-auto sm:flex-col sm:items-stretch sm:overflow-visible"
        >
          <Link to="/" activeOptions={{ exact: true }} className={navClass}>
            <LayoutDashboard className="size-4" />
            Dashboard
          </Link>
          <Link to="/servers" className={navClass}>
            <Server className="size-4" />
            Servers
          </Link>
          <Link to="/settings/account" className={navClass}>
            <Settings className="size-4" />
            Settings
          </Link>

          {showAdmin ? (
            <>
              <p className="mt-3 hidden px-2 text-xs font-medium text-muted-foreground sm:block">
                Administration
              </p>
              <Link
                to="/admin"
                activeOptions={{ exact: true }}
                className={navClass}
              >
                <LayoutGrid className="size-4" />
                Overview
              </Link>
              {adminSections.map((section) => {
                const Icon = adminIcons[section.key]
                return (
                  <Link key={section.key} to={section.to} className={navClass}>
                    <Icon className="size-4" />
                    {section.label}
                  </Link>
                )
              })}
            </>
          ) : null}
        </nav>

        <div className="mt-auto hidden sm:flex sm:flex-col">
          <UserButton className="w-full justify-start" align="end" side="top" />
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <main className="min-w-0 flex-1 p-4 sm:p-6">
          <Outlet />
        </main>
        <BrandingFooter className="border-t px-4 py-3 text-xs text-muted-foreground sm:px-6" />
      </div>
    </div>
  )
}
