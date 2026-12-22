import { Construction, type LucideIcon } from "lucide-react"
import type { ReactNode } from "react"
import { EmptyState, PageHeader } from "@/components/interface/primitives"

/// A page heading and its optional action area.
export function AdminPageHeader({
  title,
  actions,
}: {
  title: string
  actions?: ReactNode
}) {
  return <PageHeader title={title} actions={actions} />
}

/// An inert page for a reserved route whose screen is not built: it makes no
/// API calls and offers no controls.
export function AdminPlaceholder({
  title,
  icon: Icon = Construction,
}: {
  title: string
  icon?: LucideIcon
}) {
  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader title={title} />
      <EmptyState icon={Icon} title="To be constructed" />
    </div>
  )
}
