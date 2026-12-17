import { createFileRoute } from "@tanstack/react-router"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { ApiCredentialsSettings } from "@/components/admin/platform/credentials"
import { EmailSettings } from "@/components/admin/platform/email"
import { HooksSettings } from "@/components/admin/platform/hooks"
import { NoticesSettings } from "@/components/admin/platform/notices"
import { PlansSettings } from "@/components/admin/platform/plans"
import { RecipesSettings } from "@/components/admin/platform/recipes"
import { VirtAiSettings } from "@/components/admin/platform/virtai"

export const Route = createFileRoute("/_app/admin/platform")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "plan list",
      "api-credential list",
      "notice list",
      "email list",
      "recipe list",
    ])
  },
  component: PlatformScreen,
})

function PlatformScreen() {
  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Platform"
        description="Plans, API credentials, notices, email, VirtAI, recipes, and hooks, grouped on one page."
      />

      <PlansSettings />
      <ApiCredentialsSettings />
      <NoticesSettings />
      <EmailSettings />
      <VirtAiSettings />
      <RecipesSettings />
      <HooksSettings />
    </div>
  )
}
