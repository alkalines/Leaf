import { createFileRoute } from "@tanstack/react-router"
import { AdminPlaceholder } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/monitoring")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["monitoring view"])
  },
  component: MonitoringScreen,
})

function MonitoringScreen() {
  return (
    <AdminPlaceholder
      title="Monitoring"
      description="Detailed node and server monitoring is planned in the add-node-monitoring change."
    />
  )
}
