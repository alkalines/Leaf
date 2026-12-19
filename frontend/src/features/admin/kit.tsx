import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { cn } from "cn"
import type * as React from "react"
import { useState } from "react"
import { Surface } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import {
  Combobox,
  ComboboxChip,
  ComboboxChips,
  ComboboxChipsInput,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxItem,
  ComboboxList,
  ComboboxValue,
} from "@/components/ui/combobox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"

/// A titled surface holding one group of controls with an optional action row
/// and an error line.
export function Section({
  title,
  description,
  actions,
  error,
  children,
}: {
  title: string
  description?: string
  actions?: React.ReactNode
  error?: unknown
  children: React.ReactNode
}) {
  return (
    <section data-slot="settings-group" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-sm font-medium">{title}</h2>
          {description ? (
            <p className="max-w-2xl text-sm text-muted-foreground">
              {description}
            </p>
          ) : null}
        </div>
        {actions ? (
          <div className="flex shrink-0 items-center gap-2">{actions}</div>
        ) : null}
      </div>
      <Surface className="flex flex-col gap-4 p-4">
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {errorMessage(error)}
          </p>
        ) : null}
        {children}
      </Surface>
    </section>
  )
}

/// A labelled text input.
export function Field({
  id,
  label,
  value,
  onChange,
  type = "text",
  required = false,
  placeholder,
  readOnly = false,
  disabled = false,
}: {
  id: string
  label: string
  value: string
  onChange: (value: string) => void
  type?: string
  required?: boolean
  placeholder?: string
  readOnly?: boolean
  disabled?: boolean
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <Input
        id={id}
        type={type}
        required={required}
        placeholder={placeholder}
        readOnly={readOnly}
        disabled={disabled}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </div>
  )
}

/// A query returning an array or a page's data, with an empty fallback. Pass
/// `enabled: false` to skip the request, for data the caller may not read.
export function useList<T>(
  queryKey: readonly unknown[],
  fetcher: () => Promise<T[]>,
  enabled = true,
) {
  return useQuery({
    queryKey,
    enabled,
    queryFn: async () => {
      try {
        return await fetcher()
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
}

/// A mutation that invalidates the named query keys on success.
export function useAction<TInput>(
  action: (input: TInput) => Promise<unknown>,
  invalidate: readonly (readonly unknown[])[],
) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async (input: TInput) => {
      await action(input)
    },
    onSuccess: () => {
      for (const key of invalidate) {
        void queryClient.invalidateQueries({ queryKey: key })
      }
    },
  })
}

/// A row of inputs bound to state, with a submit button.
export function FormRow({
  children,
  submit,
  pending,
  onSubmit,
}: {
  children: React.ReactNode
  submit: string
  pending: boolean
  onSubmit: () => void
}) {
  return (
    <form
      className="flex flex-wrap items-end gap-3"
      onSubmit={(event) => {
        event.preventDefault()
        onSubmit()
      }}
    >
      {children}
      <Button type="submit" disabled={pending}>
        {submit}
      </Button>
    </form>
  )
}

/// A local text state hook for forms.
export function useText(initial = "") {
  return useState(initial)
}

/// A choice control built on the panel's shadcn select.
///
/// The screens model an unset choice as the empty string. Radix reserves the
/// empty string for "no value", so the control maps it to a sentinel item and
/// translates back on change.
const EMPTY_CHOICE = "__empty__"

export function SelectInput({
  id,
  value,
  onChange,
  children,
  placeholder = "Select",
  disabled = false,
  className,
  ariaLabel,
}: {
  id?: string
  value: string
  onChange: (value: string) => void
  children: React.ReactNode
  placeholder?: string
  disabled?: boolean
  className?: string
  ariaLabel?: string
}) {
  return (
    <Select
      value={value === "" ? EMPTY_CHOICE : value}
      onValueChange={(next) => onChange(next === EMPTY_CHOICE ? "" : next)}
      disabled={disabled}
    >
      <SelectTrigger
        id={id}
        aria-label={ariaLabel}
        className={cn("w-full", className)}
      >
        <SelectValue placeholder={placeholder} />
      </SelectTrigger>
      <SelectContent>{children}</SelectContent>
    </Select>
  )
}

/// One option inside [`SelectInput`], mapping the empty string to the
/// sentinel value Radix can select.
export function SelectOption({
  value,
  children,
  ...props
}: React.ComponentProps<typeof SelectItem>) {
  return (
    <SelectItem value={value === "" ? EMPTY_CHOICE : value} {...props}>
      {children}
    </SelectItem>
  )
}

/// A multiple-selection combobox with chips over string values.
///
/// Labels resolve from `options`; a selected value missing from the option
/// list still renders its raw id so a stale association stays visible.
export function MultiCombobox({
  id,
  label,
  options,
  value,
  onChange,
  placeholder = "Select…",
  emptyText = "No options found.",
}: {
  id: string
  label: string
  options: { value: string; label: string }[]
  value: string[]
  onChange: (value: string[]) => void
  placeholder?: string
  emptyText?: string
}) {
  const [container, setContainer] = useState<HTMLElement | null>(null)
  const labels = new Map(options.map((option) => [option.value, option.label]))
  const items = options.map((option) => option.value)

  return (
    <div
      className="flex flex-col gap-1.5"
      ref={(element) => {
        if (element === null) {
          return
        }
        const sheet = element.closest<HTMLElement>(
          '[data-slot="sheet-content"]',
        )
        if (sheet !== container) {
          setContainer(sheet)
        }
      }}
    >
      <Label htmlFor={id}>{label}</Label>
      <Combobox
        items={items}
        multiple
        value={value}
        onValueChange={(next) => onChange(next)}
      >
        <ComboboxChips>
          <ComboboxValue>
            {value.map((item) => (
              <ComboboxChip key={item}>{labels.get(item) ?? item}</ComboboxChip>
            ))}
          </ComboboxValue>
          <ComboboxChipsInput id={id} placeholder={placeholder} />
        </ComboboxChips>
        <ComboboxContent container={container ?? undefined}>
          <ComboboxEmpty>{emptyText}</ComboboxEmpty>
          <ComboboxList>
            {(item: string) => (
              <ComboboxItem key={item} value={item}>
                {labels.get(item) ?? item}
              </ComboboxItem>
            )}
          </ComboboxList>
        </ComboboxContent>
      </Combobox>
    </div>
  )
}
