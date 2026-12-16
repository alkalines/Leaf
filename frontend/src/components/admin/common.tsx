import type { ReactNode } from "react"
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
    <div className="flex flex-wrap items-start justify-between gap-3">
      <div className="flex flex-col gap-1">
        <h1 className="text-xl font-semibold">{title}</h1>
        {description ? (
          <p className="text-sm text-muted-foreground">{description}</p>
        ) : null}
      </div>
      {actions ? <div className="flex gap-2">{actions}</div> : null}
    </div>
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

/// A successful mutation's confirmation.
export function StatusMessage({ message }: { message: string | null }) {
  if (!message) {
    return null
  }

  return (
    <p role="status" className="text-sm text-muted-foreground">
      {message}
    </p>
  )
}
