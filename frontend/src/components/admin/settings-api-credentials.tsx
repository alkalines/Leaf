import { AdminPageHeader } from "@/components/admin/common"
import { ApiCredentialsSettings } from "@/components/admin/platform/credentials"

/// Administrator API credentials stay inert until the API access system lands
/// in the `add-api-access` change. Endpoint documentation lives in the GitHub
/// developer portal rather than an in-app endpoints table.
export function AdminApiCredentialsScreen() {
  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="API Credentials"
        description="API credential pairs used to call the panel API."
      />
      <ApiCredentialsSettings />
    </div>
  )
}
