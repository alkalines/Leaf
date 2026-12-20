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
      description="Administrative, organization, system, security, and task actions, newest first."
      detailLoader={canViewDetail ? loadEntry : undefined}
    />
  )
}
