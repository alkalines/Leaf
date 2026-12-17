import { createFileRoute, Link } from "@tanstack/react-router"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminAccess } from "@/components/admin/guard"
import { visibleSections } from "@/components/admin/permissions"
import { useSession } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/admin/")({
  beforeLoad: async ({ context }) => {
    await requireAdminAccess(context.queryClient)
  },
  component: AdminOverview,
})

function AdminOverview() {
  const session = useSession()
  const sections = session.data ? visibleSections(session.data) : []

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Administration"
        description="Manage this installation."
      />

      <div className="grid gap-2 sm:grid-cols-2">
        {sections.map((section) => (
          <Link
            key={section.key}
            to={section.to}
            className="rounded-lg border px-3 py-2 text-sm hover:bg-muted"
          >
            {section.label}
          </Link>
        ))}
      </div>
    </div>
  )
}
