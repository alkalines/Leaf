import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminVirtualizationSettingsScreen } from "@/components/admin/settings-virtualization"

export const Route = createFileRoute("/_app/admin/settings/virtualization")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "plan list",
      "recipe list",
      "panel view",
      "clustering list",
      "import list",
      "baremetal list",
      "load-balancer list",
      "passthrough list",
      "node list",
    ])
  },
  component: AdminVirtualizationSettingsScreen,
})
