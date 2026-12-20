import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { AdminMailScreen } from "@/components/admin/settings-mail"

export const Route = createFileRoute("/_app/admin/settings/mail")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "email list",
      "email view",
      "settings view",
      "settings list",
    ])
  },
  component: AdminMailScreen,
})
