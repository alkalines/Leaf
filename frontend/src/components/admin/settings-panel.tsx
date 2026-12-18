import { AdminPageHeader } from "@/components/admin/common"
import { AdminPanelSections } from "@/components/admin/panel"
import { ApiCredentialsSettings } from "@/components/admin/platform/credentials"
import { EmailSettings } from "@/components/admin/platform/email"
import { HooksSettings } from "@/components/admin/platform/hooks"
import { NoticesSettings } from "@/components/admin/platform/notices"
import { AdminGeneralSettingsSections } from "@/components/admin/settings"
import { useSession } from "@/features/sessions/hooks"
import { hasAnyPermission, hasPermission } from "./permissions"

/// Panel-level configuration: general settings, panel operations, and the
/// panel-level platform groups, stacked without page-level tabs.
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
  const canEmail = account
    ? hasAnyPermission(account, ["email list", "email view"])
    : false
  const canHooks = account ? hasPermission(account, "recipe list") : false

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Panel Settings"
        description="Panel configuration, branding, authentication, notices, email, hooks, and credentials."
      />
      {canGeneral ? <AdminGeneralSettingsSections /> : null}
      {canPanel ? <AdminPanelSections /> : null}
      {canCredentials ? <ApiCredentialsSettings /> : null}
      {canNotices ? <NoticesSettings /> : null}
      {canEmail ? <EmailSettings /> : null}
      {canHooks ? <HooksSettings /> : null}
    </div>
  )
}
