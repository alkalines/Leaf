import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { LogsScreen } from "@/components/admin/logs"

export const Route = createFileRoute("/_app/admin/logs")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["log list", "log view"])
  },
  component: LogsScreen,
})
