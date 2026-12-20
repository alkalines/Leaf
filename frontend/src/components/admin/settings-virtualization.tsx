import { AdminClusteringSections } from "@/components/admin/clustering"
import { AdminPageHeader } from "@/components/admin/common"
import { RecipesSettings } from "@/components/admin/platform/recipes"
import { useSession } from "@/features/sessions/hooks"
import { hasAnyPermission, hasPermission } from "./permissions"

/// Virtualization configuration: recipes and clustering, stacked without
/// page-level tabs.
export function AdminVirtualizationSettingsScreen() {
  const session = useSession()
  const account = session.data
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
        description="Recipes and clustering."
      />
      {canRecipes ? <RecipesSettings /> : null}
      {canClustering ? <AdminClusteringSections /> : null}
    </div>
  )
}
