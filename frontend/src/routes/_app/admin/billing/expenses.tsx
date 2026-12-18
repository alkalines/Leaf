import { createFileRoute } from "@tanstack/react-router"
import { AdminPlaceholder } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { ROOT_ADMIN_PERMISSION } from "@/components/admin/permissions"

export const Route = createFileRoute("/_app/admin/billing/expenses")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [ROOT_ADMIN_PERMISSION])
  },
  component: () => (
    <AdminPlaceholder
      title="Expenses"
      description="Billing expenses are being built."
    />
  ),
})
