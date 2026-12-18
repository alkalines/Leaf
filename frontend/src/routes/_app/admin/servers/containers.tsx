import { createFileRoute } from "@tanstack/react-router"
import { AdminPlaceholder } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { ROOT_ADMIN_PERMISSION } from "@/components/admin/permissions"

export const Route = createFileRoute("/_app/admin/servers/containers")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [ROOT_ADMIN_PERMISSION])
  },
  component: ContainersScreen,
})

function ContainersScreen() {
  return (
    <AdminPlaceholder
      title="Containers"
      description="Container management is being built with the Pelican parity work."
    />
  )
}
