import { hasAnyPermission } from "@/components/admin/permissions"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import {
  BackupsPanel,
  VmConfigurationPanel,
  VolumesPanel,
} from "./infrastructure"
import { useServer } from "./server"
import { ServerSettingsSections } from "./settings-sections"
import { ConsoleSettingsPanel, ToolsPanel } from "./tools"

/// The server settings page: common sections for both kinds, plus the VM-only
/// configuration and console sections.
export function SettingsPage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const session = useSession()

  if (server.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error)}
      </p>
    )
  }

  if (!server.data) {
    return <p className="text-sm text-muted-foreground">Loading</p>
  }

  const detail = server.data
  const account = session.data
  const canAdmin = account
    ? hasAnyPermission(account, [
        "server update",
        "server delete",
        "server power",
      ])
    : false
  const canManageBackups = account
    ? hasAnyPermission(account, ["backup list", "backup create"])
    : false

  return (
    <div className="flex flex-col gap-4">
      <ServerSettingsSections server={detail} canAdmin={canAdmin} />
      <VolumesPanel server={detail} />
      {canManageBackups || canAdmin ? <BackupsPanel server={detail} /> : null}
      <ToolsPanel server={detail} />
      {detail.kind === "vm" ? (
        <>
          <VmConfigurationPanel server={detail} />
          <ConsoleSettingsPanel server={detail} />
        </>
      ) : null}
    </div>
  )
}
