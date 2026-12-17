import { createFileRoute, Outlet } from "@tanstack/react-router"
import { requireAdminAccess } from "@/components/admin/guard"

/// The administration area. The guard runs before any admin screen renders,
/// so a non-administrator never reaches the layout; the parent `_app` route
/// swaps the normal shell for the dedicated administration shell.
export const Route = createFileRoute("/_app/admin")({
  beforeLoad: async ({ context }) => {
    const session = await requireAdminAccess(context.queryClient)

    return { session }
  },
  component: AdminLayout,
})

function AdminLayout() {
  return <Outlet />
}
