import { type AuditEntryView, getAuditLog } from "@/client"
import { AuditLogView } from "@/features/audit/audit-log"
import type { AuditScope } from "@/features/audit/hooks"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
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

/// The global audit ledger as a section of the Audit Logs screen.
export function AuditLogsSection() {
  const session = useSession()
  const account = session.data
  const canViewDetail = account ? hasPermission(account, "log view") : false

  return (
    <AuditLogView
      scope={GLOBAL_SCOPE}
      title="Audit Logs"
      description="Immutable record of administrative, organization, system, security, operational, and task actions. Newest first; filters, search, and page paging are applied by the API."
      detailLoader={canViewDetail ? loadEntry : undefined}
    />
  )
}
