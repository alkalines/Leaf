import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminMediaIsosScreen } from "@/components/admin/media/isos"

export const Route = createFileRoute("/_app/admin/media/isos")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["media list"])
  },
  component: AdminMediaIsosScreen,
})
