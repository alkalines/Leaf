import { createFileRoute, Outlet, useRouterState } from "@tanstack/react-router"
import { AdminShell } from "@/components/interface/admin-shell"
import { AppShell } from "@/components/interface/app-shell"
import { requireSession } from "@/features/sessions/guard"
import { useExtensionPoints } from "@/lib/extensions"

/// The authenticated area. The guard runs once, before the layout renders, so
/// no page has to remember to check. Administration routes swap the whole
/// shell for the dedicated admin sidebar and topbar.
export const Route = createFileRoute("/_app")({
  beforeLoad: async ({ context, location }) => {
    const session = await requireSession(context.queryClient, location.pathname)

    return { session }
  },
  component: AppLayout,
})

function AppLayout() {
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  })
  const { adminScreens } = useExtensionPoints()
  const inAdmin =
    pathname === "/admin" ||
    pathname.startsWith("/admin/") ||
    adminScreens.some((screen) => screen.route === pathname)

  if (inAdmin) {
    return (
      <AdminShell>
        <Outlet />
      </AdminShell>
    )
  }

  return (
    <AppShell>
      <Outlet />
    </AppShell>
  )
}
