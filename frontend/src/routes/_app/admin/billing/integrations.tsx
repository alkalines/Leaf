import { createFileRoute } from "@tanstack/react-router"
import { AdminPlaceholder } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { ROOT_ADMIN_PERMISSION } from "@/components/admin/permissions"

export const Route = createFileRoute("/_app/admin/billing/integrations")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [ROOT_ADMIN_PERMISSION])
  },
  component: () => (
    <AdminPlaceholder
      title="Custom Integrations"
      description="Billing integrations are being built."
    />
  ),
})
