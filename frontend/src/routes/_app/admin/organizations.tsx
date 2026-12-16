import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminOrganizationsScreen } from "@/components/admin/organizations"

export const Route = createFileRoute("/_app/admin/organizations")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["organization list"])
  },
  component: AdminOrganizationsScreen,
})
