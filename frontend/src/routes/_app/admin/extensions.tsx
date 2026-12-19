import { createFileRoute } from "@tanstack/react-router"
import { ExtensionsScreen } from "@/components/admin/extensions"
import { requireAdminPermission } from "@/components/admin/guard"

export const Route = createFileRoute("/_app/admin/extensions")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "settings view",
      "settings list",
    ])
  },
  component: ExtensionsScreen,
})
