import { createFileRoute, Link, Outlet } from "@tanstack/react-router"
import { requireAdminAccess } from "@/components/admin/guard"
import { visibleSections } from "@/components/admin/permissions"
import { useSession } from "@/features/sessions/hooks"

/// The administration shell. The guard runs before any admin screen renders,
/// so a non-administrator never reaches the layout; navigation is derived from
/// the caller's effective permissions and the available capabilities.
export const Route = createFileRoute("/_app/admin")({
  beforeLoad: async ({ context }) => {
    const session = await requireAdminAccess(context.queryClient)

    return { session }
  },
  component: AdminLayout,
})

function AdminLayout() {
  const session = useSession()
  const account = session.data
  const sections = account ? visibleSections(account) : []

  return (
    <div className="flex flex-col gap-4 sm:flex-row sm:items-start">
      <nav
        aria-label="Administration"
        className="flex shrink-0 flex-wrap gap-1 sm:w-48 sm:flex-col"
      >
        <Link
          to="/admin"
          activeOptions={{ exact: true }}
          className="rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          Overview
        </Link>
        {sections.map((section) => (
          <Link
            key={section.key}
            to={section.to}
            className="rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
          >
            {section.label}
          </Link>
        ))}
      </nav>

      <div className="min-w-0 flex-1">
        <Outlet />
      </div>
    </div>
  )
}
