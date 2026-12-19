import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminNodesScreen } from "@/components/admin/nodes"

export const Route = createFileRoute("/_app/admin/nodes/")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["node list"])
  },
  component: AdminNodesScreen,
})
