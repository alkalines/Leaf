import { AuditLogView } from "@/features/audit/audit-log"
import type { AuditScope } from "@/features/audit/hooks"

export type OrganizationAuditProps = {
  className?: string
  organizationId: string
}

/// One organization's audit log. Owners and admins see the full log; regular
/// members see only their own entries because the API scopes the response.
export function OrganizationAudit({
  className,
  organizationId,
}: OrganizationAuditProps) {
  const scope: AuditScope = { kind: "organization", organizationId }

  return (
    <div className={className}>
      <AuditLogView
        scope={scope}
        title="Audit Log"
        description="Activity recorded for this organization. The API scopes entries to your membership role."
        emptyTitle="No audit entries"
        emptyDescription="Activity for this organization will appear here."
      />
    </div>
  )
}
