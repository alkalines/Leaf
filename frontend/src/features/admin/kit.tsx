import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { cn } from "cn"
import type * as React from "react"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { toApiError } from "@/lib/api"

/// A labelled field: a text input by default, or a custom control such as a
/// select or textarea passed as its child (the child carries the same id).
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
  className,
  children,
}: {
  id: string
  label: string
  value?: string
  onChange?: (value: string) => void
  type?: string
  required?: boolean
  placeholder?: string
  readOnly?: boolean
  disabled?: boolean
  className?: string
  children?: React.ReactNode
}) {
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <Label htmlFor={id}>{label}</Label>
      {children ?? (
        <Input
          id={id}
          type={type}
          required={required}
          placeholder={placeholder}
          readOnly={readOnly}
          disabled={disabled}
          value={value ?? ""}
          onChange={(event) => onChange?.(event.target.value)}
        />
      )}
    </div>
  )
}

/// The options a query hook forwards to TanStack Query.
export type QueryDataOptions<T> = {
  enabled?: boolean
  retry?: boolean | number
  refetchInterval?:
    | number
    | false
    | ((query: { state: { data: T | undefined } }) => number | false)
}

/// A query whose fetcher failures become [`ApiError`], so every screen reads
/// the same error shape without a local try/catch.
export function useQueryData<T>(
  queryKey: readonly unknown[],
  fetcher: () => Promise<T>,
  options: QueryDataOptions<T> = {},
) {
  return useQuery({
    queryKey,
    enabled: options.enabled,
    retry: options.retry,
    refetchInterval: options.refetchInterval,
    queryFn: async () => {
      try {
        return await fetcher()
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
}

/// A query returning an array, with an empty fallback. Pass `enabled: false`
/// to skip the request, for data the caller may not read.
export function useList<T>(
  queryKey: readonly unknown[],
  fetcher: () => Promise<T[]>,
  enabled = true,
) {
  return useQueryData(queryKey, fetcher, { enabled })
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
