import { createFileRoute } from "@tanstack/react-router"
import { AdminCapabilityScreen } from "@/components/admin/capability-screens"
import { requireAdminCapability } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/volumes")({
  beforeLoad: async ({ context }) => {
    await requireAdminCapability(
      context.queryClient,
      ["volume list"],
      "volumes",
    )
  },
  component: () => (
    <AdminCapabilityScreen
      capability="volumes"
      title="Volumes"
      description="Storage volumes owned by users and organizations."
    />
  ),
})
