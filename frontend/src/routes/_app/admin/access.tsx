import { createFileRoute } from "@tanstack/react-router"
import { AdminAccessScreen } from "@/components/admin/access"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/access")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["role list"])
  },
  component: AdminAccessScreen,
})
