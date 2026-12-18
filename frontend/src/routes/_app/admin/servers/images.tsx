import { createFileRoute } from "@tanstack/react-router"
import { AdminPlaceholder } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { ROOT_ADMIN_PERMISSION } from "@/components/admin/permissions"

export const Route = createFileRoute("/_app/admin/servers/images")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [ROOT_ADMIN_PERMISSION])
  },
  component: DockerImagesScreen,
})

function DockerImagesScreen() {
  return (
    <AdminPlaceholder
      title="Docker Images"
      description="Docker images and eggs are being built with the Pelican parity work."
    />
  )
}
