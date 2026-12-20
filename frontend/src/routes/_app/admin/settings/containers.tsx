import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminContainerSettingsScreen } from "@/components/admin/settings-containers"

export const Route = createFileRoute("/_app/admin/settings/containers")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "settings view",
      "settings list",
    ])
  },
  component: AdminContainerSettingsScreen,
})
