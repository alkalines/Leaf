import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminAuthenticationScreen } from "@/components/admin/settings-authentication"

export const Route = createFileRoute("/_app/admin/settings/authentication")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "sso list",
      "sso view",
      "sso create",
      "sso update",
    ])
  },
  component: AdminAuthenticationScreen,
})
