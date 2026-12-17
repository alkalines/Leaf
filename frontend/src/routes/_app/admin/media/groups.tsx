import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminMediaGroupsScreen } from "@/components/admin/media/groups"

export const Route = createFileRoute("/_app/admin/media/groups")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["media list"])
  },
  component: AdminMediaGroupsScreen,
})
