import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { MountsScreen } from "@/components/admin/mounts"

export const Route = createFileRoute("/_app/admin/mounts")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "mount list",
      "mount view",
    ])
  },
  component: MountsScreen,
})
