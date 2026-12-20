import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminOperatingSystemsScreen } from "@/components/admin/media/operating-systems"

export const Route = createFileRoute("/_app/admin/servers/operating-systems")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["media list"])
  },
  component: AdminOperatingSystemsScreen,
})
