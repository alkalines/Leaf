import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { NetworkScreen } from "@/features/admin/network-screen"

export const Route = createFileRoute("/_app/admin/network")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "network list",
      "ip-pool list",
    ])
  },
  component: NetworkScreen,
})
