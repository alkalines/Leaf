import { createFileRoute } from "@tanstack/react-router"
import { ActivityLogsScreen } from "@/components/admin/activity-logs"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/activity-logs")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "log list",
      "log view",
      "monitoring view",
    ])
  },
  component: ActivityLogsScreen,
})
