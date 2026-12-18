import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminServersScreen } from "@/components/admin/servers"

export const Route = createFileRoute("/_app/admin/servers/vms")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["server list"])
  },
  component: AdminServersScreen,
})
