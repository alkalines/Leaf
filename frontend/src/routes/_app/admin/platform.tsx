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
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"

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
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Platform"
        description="Plans, API credentials, notices, email, VirtAI, recipes, and hooks."
      />

      <Tabs defaultValue="plans" className="gap-4">
        <TabsList className="h-auto flex-wrap justify-start">
          <TabsTrigger value="plans">Plans</TabsTrigger>
          <TabsTrigger value="credentials">API credentials</TabsTrigger>
          <TabsTrigger value="notices">Notices</TabsTrigger>
          <TabsTrigger value="email">Email</TabsTrigger>
          <TabsTrigger value="virtai">VirtAI</TabsTrigger>
          <TabsTrigger value="recipes">Recipes</TabsTrigger>
          <TabsTrigger value="hooks">Hooks</TabsTrigger>
        </TabsList>
        <TabsContent value="plans">
          <PlansSettings />
        </TabsContent>
        <TabsContent value="credentials">
          <ApiCredentialsSettings />
        </TabsContent>
        <TabsContent value="notices">
          <NoticesSettings />
        </TabsContent>
        <TabsContent value="email">
          <EmailSettings />
        </TabsContent>
        <TabsContent value="virtai">
          <VirtAiSettings />
        </TabsContent>
        <TabsContent value="recipes">
          <RecipesSettings />
        </TabsContent>
        <TabsContent value="hooks">
          <HooksSettings />
        </TabsContent>
      </Tabs>
    </div>
  )
}
