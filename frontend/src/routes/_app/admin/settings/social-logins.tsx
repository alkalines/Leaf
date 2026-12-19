import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminSocialLoginsScreen } from "@/components/admin/settings-social"

export const Route = createFileRoute("/_app/admin/settings/social-logins")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "sso list",
      "sso view",
      "sso create",
      "sso update",
    ])
  },
  component: AdminSocialLoginsScreen,
})
