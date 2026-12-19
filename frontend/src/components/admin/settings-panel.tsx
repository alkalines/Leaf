import { AdminPageHeader } from "@/components/admin/common"
import { AdminPanelSections } from "@/components/admin/panel"
import { ApiCredentialsSettings } from "@/components/admin/platform/credentials"
import { NoticesSettings } from "@/components/admin/platform/notices"
import { AdminGeneralSettingsSections } from "@/components/admin/settings"
import { useSession } from "@/features/sessions/hooks"
import { hasAnyPermission, hasPermission } from "./permissions"

/// Panel-level configuration: general settings, panel operations, notices, and
/// API credentials, stacked without page-level tabs.
export function AdminPanelSettingsScreen() {
  const session = useSession()
  const account = session.data
  const canGeneral = account
    ? hasAnyPermission(account, ["settings view", "settings list"])
    : false
  const canPanel = account
    ? hasAnyPermission(account, ["panel view", "panel update"])
    : false
  const canCredentials = account
    ? hasPermission(account, "api-credential list")
    : false
  const canNotices = account ? hasPermission(account, "notice list") : false

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Panel Settings"
        description="Branding, appearance, authentication security, notices, credentials, and panel operations."
      />
      {canGeneral ? <AdminGeneralSettingsSections /> : null}
      {canPanel ? <AdminPanelSections /> : null}
      {canCredentials ? <ApiCredentialsSettings /> : null}
      {canNotices ? <NoticesSettings /> : null}
    </div>
  )
}
