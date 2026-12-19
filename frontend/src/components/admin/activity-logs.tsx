import { useSession } from "@/features/sessions/hooks"
import { ActivitySection } from "./activity"
import { AuditLogsSection } from "./audit-logs"
import { AdminPageHeader } from "./common"
import { PanelLogsSection } from "./logs"
import { OperationsSection } from "./operations"
import { hasPermission } from "./permissions"

/// The unified Activity Logs screen: activity feed, operations, audit log, and
/// panel log files as permission-gated stacked sections.
export function ActivityLogsScreen() {
  const account = useSession().data
  const canListLogs = account ? hasPermission(account, "log list") : false
  const canViewLogs = account ? hasPermission(account, "log view") : false
  const canMonitor = account ? hasPermission(account, "monitoring view") : false

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Activity Logs"
        description="Activity feed, operations, audit log, and panel logs."
      />
      {canListLogs ? <ActivitySection /> : null}
      {canListLogs || canMonitor ? <OperationsSection /> : null}
      {canListLogs ? <AuditLogsSection /> : null}
      {canListLogs || canViewLogs ? <PanelLogsSection /> : null}
    </div>
  )
}
