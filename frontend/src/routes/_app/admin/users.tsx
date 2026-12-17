import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminUsersScreen } from "@/components/admin/users"

export const Route = createFileRoute("/_app/admin/users")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["user list"])
  },
  component: AdminUsersScreen,
})
