//! A side sheet holding one create or edit form.

import type { ReactNode } from "react"
import { ErrorAlert } from "@/components/interface/primitives"

import { Button } from "@/components/ui/button"
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"

export type FormSheetProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  description?: string
  submitLabel: string
  pending?: boolean
  error?: unknown
  onSubmit: () => void
  children: ReactNode
}

/// A right-side sheet with a title, an error line, and cancel/save actions.
export function FormSheet({
  open,
  onOpenChange,
  title,
  description,
  submitLabel,
  pending = false,
  error,
  onSubmit,
  children,
}: FormSheetProps) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right">
        <SheetHeader>
          <SheetTitle>{title}</SheetTitle>
          {description ? (
            <SheetDescription>{description}</SheetDescription>
          ) : null}
        </SheetHeader>
        <ErrorAlert error={error} />
        <form
          className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto"
          onSubmit={(event) => {
            event.preventDefault()
            onSubmit()
          }}
        >
          {children}
          <SheetFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenChange(false)}
            >
              Cancel
            </Button>
            <Button type="submit" disabled={pending}>
              {pending ? "Saving" : submitLabel}
            </Button>
          </SheetFooter>
        </form>
      </SheetContent>
    </Sheet>
  )
}
