import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminApiCredentialsScreen } from "@/components/admin/settings-api-credentials"

export const Route = createFileRoute("/_app/admin/settings/api-credentials")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["api-credential list"])
  },
  component: AdminApiCredentialsScreen,
})
