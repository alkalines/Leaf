import { useState } from "react"

/// One create/edit sheet's open state and draft value. Opening starts from the
/// empty draft or an explicit initial value; closing resets the draft.
export function useDraftSheet<T>(empty: T) {
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState<T>(empty)

  function openSheet(initial: T = empty) {
    setDraft(initial)
    setOpen(true)
  }

  function closeSheet() {
    setOpen(false)
    setDraft(empty)
  }

  return { open, setOpen, draft, setDraft, openSheet, closeSheet }
}
