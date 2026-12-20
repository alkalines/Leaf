//! The shared field for collecting multiple values as removable chips.

import { X } from "lucide-react"
import type * as React from "react"
import { useMemo, useRef, useState } from "react"
import { Label } from "@/components/ui/label"

/// One suggested value. `values` lets a grouped option such as a region add
/// every member value at once; `value` stays the option's own identity.
export type MultiValueOption = {
  value: string
  label: string
  values?: string[]
}

/// A multi-value chip input used for both free-form lists and option-backed
/// selections. Values commit on Enter, blur, comma, newline, or option click;
/// Backspace in an empty input removes the last chip.
export function MultiValueInput({
  id,
  label,
  value,
  onChange,
  options = [],
  allowCustom = true,
  placeholder = "Add value…",
  emptyText = "No options found.",
  disabled = false,
  required = false,
}: {
  id: string
  label: string
  value: string[]
  onChange: (next: string[]) => void
  options?: readonly MultiValueOption[]
  allowCustom?: boolean
  placeholder?: string
  emptyText?: string
  disabled?: boolean
  required?: boolean
}) {
  const [text, setText] = useState("")
  const [open, setOpen] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  const listboxId = `${id}-options`

  const labels = useMemo(
    () => new Map(options.map((option) => [option.value, option.label])),
    [options],
  )

  const selected = useMemo(() => new Set(value), [value])

  const visibleOptions = useMemo(() => {
    const query = text.trim().toLowerCase()

    return options.filter((option) => {
      const alreadySelected = option.values
        ? option.values.every((item) => selected.has(item))
        : selected.has(option.value)
      if (alreadySelected) {
        return false
      }
      if (query === "") {
        return true
      }
      return (
        option.label.toLowerCase().includes(query) ||
        option.value.toLowerCase().includes(query) ||
        (option.values?.some((item) => item.toLowerCase().includes(query)) ??
          false)
      )
    })
  }, [options, selected, text])

  function addValues(incoming: readonly string[]) {
    const next = [...value]
    for (const item of incoming) {
      const trimmed = item.trim()
      if (trimmed !== "" && !next.includes(trimmed)) {
        next.push(trimmed)
      }
    }
    if (next.length !== value.length) {
      onChange(next)
    }
  }

  function resolveTokens(raw: readonly string[]): string[] {
    const resolved: string[] = []
    for (const part of raw) {
      const token = part.trim()
      if (token === "") {
        continue
      }
      const option = options.find(
        (entry) =>
          entry.value === token ||
          entry.label.toLowerCase() === token.toLowerCase(),
      )
      if (option) {
        resolved.push(...(option.values ?? [option.value]))
      } else if (allowCustom) {
        resolved.push(token)
      }
    }
    return resolved
  }

  function commitTokens(raw: readonly string[]) {
    addValues(resolveTokens(raw))
  }

  function commitText() {
    if (text.trim() === "") {
      return
    }
    commitTokens(text.split(/[\n,]/))
    setText("")
  }

  function pickOption(option: MultiValueOption) {
    addValues(option.values ?? [option.value])
    setText("")
    inputRef.current?.focus()
  }

  function removeValue(item: string) {
    onChange(value.filter((entry) => entry !== item))
  }

  function handleChange(event: React.ChangeEvent<HTMLInputElement>) {
    const next = event.target.value
    if (/[,\n]/.test(next)) {
      const parts = next.split(/[,\n]/)
      const remainder = parts.pop() ?? ""
      commitTokens(parts)
      setText(remainder)
      return
    }
    setText(next)
  }

  function handlePaste(event: React.ClipboardEvent<HTMLInputElement>) {
    const pasted = event.clipboardData.getData("text")
    if (!/[,\n]/.test(pasted)) {
      return
    }
    event.preventDefault()
    commitTokens(`${text}${pasted}`.split(/[\n,]/))
    setText("")
  }

  function handleKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter") {
      if (text.trim() !== "") {
        event.preventDefault()
        const token = text.trim()
        const exact = options.find(
          (option) =>
            option.value === token ||
            option.label.toLowerCase() === token.toLowerCase(),
        )
        if (exact) {
          pickOption(exact)
          return
        }
        if (!allowCustom && visibleOptions.length > 0) {
          event.preventDefault()
          pickOption(visibleOptions[0])
          return
        }
        commitText()
        return
      }
      if (!allowCustom && visibleOptions.length > 0) {
        event.preventDefault()
        pickOption(visibleOptions[0])
      }
      return
    }
    if (event.key === "Backspace" && text === "" && value.length > 0) {
      event.preventDefault()
      removeValue(value[value.length - 1])
      return
    }
    if (event.key === "Escape") {
      setOpen(false)
    }
  }

  const showOptions = open && options.length > 0

  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <div className="relative">
        <div className="flex min-h-8 flex-wrap items-center gap-1 rounded-md border border-input bg-transparent px-2.5 py-1 text-sm transition-colors focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/50 has-aria-invalid:border-destructive has-aria-invalid:ring-3 has-aria-invalid:ring-destructive/20">
          {value.map((item) => {
            const itemLabel = labels.get(item) ?? item
            return (
              <span
                key={item}
                className="inline-flex h-6 items-center gap-1 rounded-sm bg-muted px-1.5 text-xs font-medium whitespace-nowrap text-foreground"
              >
                {itemLabel}
                <button
                  type="button"
                  aria-label={`Remove ${itemLabel}`}
                  disabled={disabled}
                  className="text-muted-foreground transition-colors hover:text-foreground disabled:pointer-events-none"
                  onClick={(event) => {
                    event.stopPropagation()
                    removeValue(item)
                  }}
                >
                  <X className="size-3" />
                </button>
              </span>
            )
          })}
          <input
            ref={inputRef}
            id={id}
            className="min-w-16 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground disabled:cursor-not-allowed disabled:opacity-50"
            value={text}
            disabled={disabled}
            required={required && value.length === 0}
            placeholder={value.length === 0 ? placeholder : ""}
            autoComplete="off"
            role="combobox"
            aria-expanded={showOptions}
            aria-controls={showOptions ? listboxId : undefined}
            aria-autocomplete="list"
            onFocus={() => setOpen(true)}
            onBlur={() => {
              commitText()
              setOpen(false)
            }}
            onChange={handleChange}
            onPaste={handlePaste}
            onKeyDown={handleKeyDown}
          />
        </div>
        {/* oxlint-disable jsx-a11y/prefer-tag-over-role -- the combobox listbox is a custom widget; a native select would change its behavior. */}
        {showOptions ? (
          <div
            id={listboxId}
            role="listbox"
            className="absolute top-full left-0 z-50 mt-1 max-h-64 w-full overflow-y-auto rounded-md border bg-popover p-1 text-popover-foreground animate-in fade-in-0 duration-[125ms] ease-out motion-safe:slide-in-from-top-1"
          >
            {visibleOptions.length === 0 ? (
              <p className="px-2 py-1.5 text-sm text-muted-foreground">
                {emptyText}
              </p>
            ) : (
              visibleOptions.map((option) => (
                <button
                  key={option.value}
                  type="button"
                  role="option"
                  aria-selected={false}
                  className="flex w-full cursor-default items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm outline-hidden select-none hover:bg-muted focus-visible:bg-muted"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => pickOption(option)}
                >
                  {option.label}
                </button>
              ))
            )}
          </div>
        ) : null}
        {/* oxlint-enable jsx-a11y/prefer-tag-over-role */}
      </div>
    </div>
  )
}
