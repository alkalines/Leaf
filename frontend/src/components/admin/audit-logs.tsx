import { type AuditEntryView, getAuditLog } from "@/client"
import { AuditLogView } from "@/features/audit/audit-log"
import type { AuditScope } from "@/features/audit/hooks"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

const GLOBAL_SCOPE: AuditScope = { kind: "global" }

async function loadEntry(entry: AuditEntryView): Promise<AuditEntryView> {
  try {
    const { data } = await getAuditLog({
      path: { id: entry.id },
      throwOnError: true,
    })

    return data
  } catch (error) {
    throw toApiError(error)
  }
}

export function AdminAuditLogsScreen() {
  const session = useSession()
  const account = session.data
  const canViewDetail = account ? hasPermission(account, "log view") : false

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Audit Logs"
        description="Immutable record of administrative, organization, system, and security actions."
      />
      <AuditLogView
        scope={GLOBAL_SCOPE}
        title="Audit entries"
        description="Newest first. Filters and cursor paging are applied by the API."
        detailLoader={canViewDetail ? loadEntry : undefined}
        emptyTitle="No audit entries"
        emptyDescription="No entries match the current filters."
      />
    </div>
  )
}
