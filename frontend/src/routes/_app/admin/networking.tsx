import { createFileRoute } from "@tanstack/react-router"
import { AdminCapabilityScreen } from "@/components/admin/capability-screens"
import { requireAdminCapability } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/networking")({
  beforeLoad: async ({ context }) => {
    await requireAdminCapability(
      context.queryClient,
      ["network list"],
      "networking",
    )
  },
  component: () => (
    <AdminCapabilityScreen
      capability="networking"
      title="Networking"
      description="IP pools, subnets, and related networking resources."
    />
  ),
})
