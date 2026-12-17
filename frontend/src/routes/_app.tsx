import {
  createFileRoute,
  Link,
  Outlet,
  useRouter,
} from "@tanstack/react-router"
import { LayoutDashboard, LogOut, Server, User } from "lucide-react"
import { Button } from "@/components/ui/button"
import { hasResource, useGrants } from "@/features/sessions/grants"
import { requireSession } from "@/features/sessions/guard"
import { useLogout, useSession } from "@/features/sessions/hooks"

/// The authenticated area. The guard runs once, before the layout renders, so
/// no page has to remember to check.
export const Route = createFileRoute("/_app")({
  beforeLoad: async ({ context }) => {
    const session = await requireSession(context.queryClient)

    return { session }
  },
  component: AppLayout,
})

/// One administration link and the resource that unlocks it.
const ADMIN_LINKS: { to: string; label: string; resource: string }[] = [
  { to: "/admin/nodes", label: "Nodes", resource: "nodes" },
  { to: "/admin/users", label: "Users", resource: "users" },
  { to: "/admin/media", label: "Media", resource: "media" },
  { to: "/admin/storage", label: "Storage", resource: "storage" },
  { to: "/admin/network", label: "Network", resource: "ip_pools" },
  { to: "/admin/dns", label: "DNS", resource: "dns" },
  { to: "/admin/firewall", label: "Firewall", resource: "firewall" },
  { to: "/admin/backups", label: "Backups", resource: "backups" },
  { to: "/admin/operations", label: "Operations", resource: "monitoring" },
  { to: "/admin/clustering", label: "Clustering", resource: "nodes" },
  { to: "/admin/platform", label: "Platform", resource: "plans" },
  { to: "/admin/panel", label: "Panel", resource: "settings" },
  { to: "/admin/security", label: "Security", resource: "settings" },
]

function AppLayout() {
  const session = useSession()
  const logout = useLogout()
  const router = useRouter()
  const grants = useGrants()
  const account = session.data
  const isAdmin = account?.is_admin ?? false
  const links = isAdmin
    ? ADMIN_LINKS.filter((link) => hasResource(grants.data, link.resource))
    : []

  return (
    <div className="flex min-h-screen flex-col sm:flex-row">
      {/* One nav, laid out along the top on a phone and down the side on a
          wider screen: a second copy for small screens would double every link
          in the accessible tree. */}
      <aside className="flex shrink-0 flex-wrap items-center gap-1 border-b p-2 sm:w-56 sm:flex-col sm:flex-nowrap sm:items-stretch sm:border-b-0 sm:border-r sm:p-3">
        <Link
          to="/"
          className="mb-2 hidden items-center gap-2 px-2 py-1 text-sm font-semibold sm:flex"
        >
          <LayoutDashboard className="size-4" />
          Leaf
        </Link>

        <Link
          to="/"
          activeOptions={{ exact: true }}
          className="flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          <LayoutDashboard className="size-4" />
          Dashboard
        </Link>
        <Link
          to="/servers"
          className="flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          <Server className="size-4" />
          Servers
        </Link>
        <Link
          to="/account"
          className="flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          <User className="size-4" />
          Account
        </Link>

        {links.length > 0 ? (
          <>
            <p className="mt-3 hidden px-2 text-xs font-medium text-muted-foreground sm:block">
              Administration
            </p>
            {links.map((link) => (
              <Link
                key={link.to}
                to={link.to}
                className="flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
              >
                {link.label}
              </Link>
            ))}
          </>
        ) : null}

        <div className="ml-auto flex shrink-0 items-center gap-2 sm:mt-auto sm:ml-0 sm:flex-col sm:items-stretch">
          <p className="hidden px-2 text-xs text-muted-foreground sm:block">
            {account?.email}
          </p>
          <Button
            variant="outline"
            size="sm"
            disabled={logout.isPending}
            onClick={() =>
              logout.mutate(undefined, {
                onSuccess: () => void router.navigate({ to: "/login" }),
              })
            }
          >
            <LogOut className="size-4" />
            {/* The label is what pushes the bar past a phone's width; the icon
                keeps the control reachable and the action is still named for a
                screen reader. */}
            <span className="sr-only sm:not-sr-only">Sign out</span>
          </Button>
        </div>
      </aside>

      <main className="min-w-0 flex-1 p-4 sm:p-6">
        <Outlet />
      </main>
    </div>
  )
}
