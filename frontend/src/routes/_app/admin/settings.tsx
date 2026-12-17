import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminSettingsScreen } from "@/components/admin/settings"

export const Route = createFileRoute("/_app/admin/settings")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "settings view",
      "settings list",
    ])
  },
  component: AdminSettingsScreen,
})
