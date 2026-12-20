import { PageHeader } from "@/components/interface/primitives"
import { AuditLogView } from "@/features/audit/audit-log"
import type { AuditScope } from "@/features/audit/hooks"

/// The audit feed for one server.
export function ActivityLogPage({ serverId }: { serverId: string }) {
  const scope: AuditScope = { kind: "server", serverId }

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Activity Log"
        description="Audit entries recorded for this server."
      />
      <AuditLogView
        scope={scope}
        title="Activity Log"
        description="Events recorded for this server."
      />
    </div>
  )
}
