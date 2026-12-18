import { createFileRoute } from "@tanstack/react-router"
import { AdminPlaceholder } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { ROOT_ADMIN_PERMISSION } from "@/components/admin/permissions"

export const Route = createFileRoute("/_app/admin/settings/containers")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [ROOT_ADMIN_PERMISSION])
  },
  component: ContainerSettingsScreen,
})

function ContainerSettingsScreen() {
  return (
    <AdminPlaceholder
      title="Container Settings"
      description="Container runtime settings are being built with the Pelican parity work."
    />
  )
}
