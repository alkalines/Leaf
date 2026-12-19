import { createFileRoute } from "@tanstack/react-router"
import { AdminAuditLogsScreen } from "@/components/admin/audit-logs"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/audit-logs")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["log list"])
  },
  component: AdminAuditLogsScreen,
})
