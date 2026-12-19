import { createFileRoute } from "@tanstack/react-router"
import { AdminActivityScreen } from "@/components/admin/activity"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/activity")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["log list"])
  },
  component: AdminActivityScreen,
})
