import { createFileRoute } from "@tanstack/react-router"
import { AdminBackupSettingsScreen } from "@/components/admin/backup-settings"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/settings/backups")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["backup list"])
  },
  component: AdminBackupSettingsScreen,
})
