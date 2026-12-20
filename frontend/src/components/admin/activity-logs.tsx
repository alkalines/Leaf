import { useSession } from "@/features/sessions/hooks"
import { AuditLogsSection } from "./audit-logs"
import { AdminPageHeader } from "./common"
import { PanelLogsSection } from "./logs"
import { OperationsSection } from "./operations"
import { hasPermission } from "./permissions"

/// The unified Audit Logs screen: audit ledger, live tasks, alerts, and panel
/// log files as permission-gated stacked sections.
export function AuditLogsScreen() {
  const account = useSession().data
  const canListLogs = account ? hasPermission(account, "log list") : false
  const canViewLogs = account ? hasPermission(account, "log view") : false
  const canMonitor = account ? hasPermission(account, "monitoring view") : false

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Audit Logs"
        description="Audit ledger, live tasks, alerts, and panel logs."
      />
      {canListLogs ? <AuditLogsSection /> : null}
      {canListLogs || canMonitor ? <OperationsSection /> : null}
      {canListLogs || canViewLogs ? <PanelLogsSection /> : null}
    </div>
  )
}
