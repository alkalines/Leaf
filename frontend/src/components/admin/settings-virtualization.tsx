import { AdminClusteringSections } from "@/components/admin/clustering"
import { AdminPageHeader } from "@/components/admin/common"
import { PlansSettings } from "@/components/admin/platform/plans"
import { RecipesSettings } from "@/components/admin/platform/recipes"
import { VirtAiSettings } from "@/components/admin/platform/virtai"
import { useSession } from "@/features/sessions/hooks"
import { hasAnyPermission, hasPermission } from "./permissions"

/// Virtualization configuration: plans, VirtAI, recipes, and clustering,
/// stacked without page-level tabs.
export function AdminVirtualizationSettingsScreen() {
  const session = useSession()
  const account = session.data
  const canPlans = account ? hasPermission(account, "plan list") : false
  const canVirtAi = account ? hasPermission(account, "panel view") : false
  const canRecipes = account ? hasPermission(account, "recipe list") : false
  const canClustering = account
    ? hasAnyPermission(account, [
        "clustering list",
        "import list",
        "baremetal list",
        "load-balancer list",
        "passthrough list",
        "node list",
      ])
    : false

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Virtualization Settings"
        description="Plans, VirtAI, recipes, and clustering."
      />
      {canPlans ? <PlansSettings /> : null}
      {canVirtAi ? <VirtAiSettings /> : null}
      {canRecipes ? <RecipesSettings /> : null}
      {canClustering ? <AdminClusteringSections /> : null}
    </div>
  )
}
