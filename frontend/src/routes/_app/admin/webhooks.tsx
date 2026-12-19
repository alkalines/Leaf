import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { WebhooksScreen } from "@/components/admin/webhooks"

export const Route = createFileRoute("/_app/admin/webhooks")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["log list"])
  },
  component: WebhooksScreen,
})
