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
  /// The record or selection the form acts on, such as a volume name.
  target?: string
  submitLabel: string
  pending?: boolean
  error?: unknown
  onSubmit: () => void
  children: ReactNode
}

/// A right-side sheet with a title, the record it acts on, an error line, and
/// cancel/save actions.
export function FormSheet({
  open,
  onOpenChange,
  title,
  target,
  submitLabel,
  pending = false,
  error,
  onSubmit,
  children,
}: FormSheetProps) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        {...(target ? {} : { "aria-describedby": undefined })}
      >
        <SheetHeader>
          <SheetTitle>{title}</SheetTitle>
          {target ? <SheetDescription>{target}</SheetDescription> : null}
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
