import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminMediaTemplatesScreen } from "@/components/admin/media/templates"

export const Route = createFileRoute("/_app/admin/media/templates")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["media list"])
  },
  component: AdminMediaTemplatesScreen,
})
