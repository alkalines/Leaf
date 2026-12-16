import { createFileRoute, Link, Outlet } from "@tanstack/react-router"
import { LayoutDashboard, Server, Settings, Shield } from "lucide-react"

import { OrganizationSwitcher } from "@/components/auth/organization/organization-switcher"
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
  "flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"

function AppLayout() {
  const session = useSession()
  const account = session.data
  const isAdmin = account?.is_admin ?? false

  return (
    <div className="flex min-h-screen flex-col sm:flex-row">
      {/* One nav, laid out along the top on a phone and down the side on a
          wider screen: a second copy for small screens would double every link
          in the accessible tree. */}
      <aside className="flex shrink-0 flex-wrap items-center gap-1 border-b p-2 sm:w-56 sm:flex-col sm:flex-nowrap sm:items-stretch sm:border-r sm:border-b-0 sm:p-3">
        <Link
          to="/"
          className="mb-2 hidden items-center gap-2 px-2 py-1 text-sm font-semibold sm:flex"
        >
          <Brandmark />
        </Link>

        <OrganizationSwitcher className="mb-2" />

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

        {isAdmin ? (
          <>
            <p className="mt-3 hidden px-2 text-xs font-medium text-muted-foreground sm:block">
              Administration
            </p>
            <Link to="/admin" className={navClass}>
              <Shield className="size-4" />
              Admin
            </Link>
          </>
        ) : null}

        <div className="mt-auto flex shrink-0 items-center gap-2 sm:ml-0 sm:flex-col sm:items-stretch">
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
