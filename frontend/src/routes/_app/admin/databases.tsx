import { createFileRoute } from "@tanstack/react-router"
import { DatabaseHostsScreen } from "@/components/admin/database-hosts"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/databases")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "database list",
      "database view",
    ])
  },
  component: DatabaseHostsScreen,
})
