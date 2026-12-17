import type { ReactNode } from "react"
import { PageHeader } from "@/components/interface/primitives"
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
