import { createFileRoute } from "@tanstack/react-router"
import { AdminCapabilityScreen } from "@/components/admin/capability-screens"
import { requireAdminCapability } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/monitoring")({
  beforeLoad: async ({ context }) => {
    await requireAdminCapability(
      context.queryClient,
      ["monitoring view"],
      "monitoring",
    )
  },
  component: () => (
    <AdminCapabilityScreen
      capability="monitoring"
      title="Monitoring"
      description="Node and fleet health, utilization, and alerts."
    />
  ),
})
