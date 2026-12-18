import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminPanelSettingsScreen } from "@/components/admin/settings-panel"

export const Route = createFileRoute("/_app/admin/settings/")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "settings view",
      "settings list",
      "panel view",
      "panel update",
      "api-credential list",
      "notice list",
      "email list",
      "email view",
      "recipe list",
    ])
  },
  component: AdminPanelSettingsScreen,
})
