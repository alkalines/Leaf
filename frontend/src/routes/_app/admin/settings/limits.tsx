import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminLimitsSecurityScreen } from "@/components/admin/settings-limits"

export const Route = createFileRoute("/_app/admin/settings/limits")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "settings view",
      "settings list",
      "panel view",
      "panel update",
    ])
  },
  component: AdminLimitsSecurityScreen,
})
