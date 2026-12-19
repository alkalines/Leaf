import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { HealthScreen } from "@/components/admin/health"

export const Route = createFileRoute("/_app/admin/health")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["health view"])
  },
  component: HealthScreen,
})
