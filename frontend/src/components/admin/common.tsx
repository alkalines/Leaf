import { Construction, type LucideIcon } from "lucide-react"
import type { ReactNode } from "react"
import { EmptyState, PageHeader } from "@/components/interface/primitives"
import { errorMessage } from "@/features/sessions/hooks"

/// A page heading and its optional action area.
export function AdminPageHeader({
  title,
  description,
  actions,
}: {
  title: string
  description?: string
  actions?: ReactNode
}) {
  return (
    <PageHeader title={title} description={description} actions={actions} />
  )
}

/// An API failure shown with the panel's own detail message.
export function ErrorAlert({ error }: { error: unknown }) {
  if (!error) {
    return null
  }

  return (
    <p role="alert" className="text-sm text-destructive">
      {errorMessage(error)}
    </p>
  )
}

/// An inert page for a declared to-be-constructed area: it explains the state
/// and makes no API calls or offers no controls.
export function AdminPlaceholder({
  title,
  description,
  icon: Icon = Construction,
}: {
  title: string
  description: string
  icon?: LucideIcon
}) {
  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader title={title} />
      <EmptyState
        icon={Icon}
        title="To be constructed"
        description={description}
      />
    </div>
  )
}
