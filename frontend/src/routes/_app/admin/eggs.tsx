import { createFileRoute } from "@tanstack/react-router"
import { EggsScreen } from "@/components/admin/eggs"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/eggs")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["egg list", "egg view"])
  },
  component: EggsScreen,
})
