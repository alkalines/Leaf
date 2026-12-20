import { AdminPageHeader } from "@/components/admin/common"
import { NoticesSettings } from "@/components/admin/platform/notices"
import { AdminGeneralSettingsSections } from "@/components/admin/settings"
import { useSession } from "@/features/sessions/hooks"
import { hasAnyPermission, hasPermission } from "./permissions"

/// Panel-level configuration: branding, appearance, display, and notices.
export function AdminPanelSettingsScreen() {
  const session = useSession()
  const account = session.data
  const canGeneral = account
    ? hasAnyPermission(account, ["settings view", "settings list"])
    : false
  const canNotices = account ? hasPermission(account, "notice list") : false

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Panel Settings"
        description="Branding, appearance, display, and notices."
      />
      {canGeneral ? <AdminGeneralSettingsSections /> : null}
      {canNotices ? <NoticesSettings /> : null}
    </div>
  )
}
