import { cn } from "cn"
import { AuditLogView } from "@/features/audit/audit-log"
import type { AuditScope } from "@/features/audit/hooks"

const ACCOUNT_SCOPE: AuditScope = { kind: "account" }

export type ActivitySettingsProps = {
  className?: string
}

/// The caller's own audit activity, backed by the account audit feed.
export function ActivitySettings({ className }: ActivitySettingsProps) {
  return (
    <div className={cn("flex w-full flex-col gap-4 md:gap-6", className)}>
      <AuditLogView
        scope={ACCOUNT_SCOPE}
        title="Activity"
        description="Your own actions recorded by the panel."
        emptyTitle="No activity yet"
        emptyDescription="Your actions in the panel will appear here."
      />
    </div>
  )
}
