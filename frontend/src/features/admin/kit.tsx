import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { cn } from "cn"
import type * as React from "react"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"

/// One column of a table screen.
export type Column<T> = {
  header: string
  render: (row: T) => React.ReactNode
}

/// A card holding a titled section with optional actions and an error line.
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
    <Card>
      <CardHeader className="flex flex-row items-start justify-between gap-2">
        <div className="flex flex-col gap-1">
          <CardTitle>{title}</CardTitle>
          {description ? (
            <CardDescription>{description}</CardDescription>
          ) : null}
        </div>
        {actions ? <div className="flex gap-2">{actions}</div> : null}
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {errorMessage(error)}
          </p>
        ) : null}
        {children}
      </CardContent>
    </Card>
  )
}

/// A read-only table of rows.
export function DataTable<T>({
  columns,
  rows,
  rowKey,
  empty = "Nothing yet.",
}: {
  columns: Column<T>[]
  rows: T[]
  rowKey: (row: T, index: number) => string
  empty?: string
}) {
  if (rows.length === 0) {
    return <p className="text-sm text-muted-foreground">{empty}</p>
  }

  return (
    <Table>
      <TableHeader>
        <TableRow>
          {columns.map((column) => (
            <TableHead key={column.header}>{column.header}</TableHead>
          ))}
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((row, index) => (
          <TableRow key={rowKey(row, index)}>
            {columns.map((column) => (
              <TableCell key={column.header}>{column.render(row)}</TableCell>
            ))}
          </TableRow>
        ))}
      </TableBody>
    </Table>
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
}: {
  id: string
  label: string
  value: string
  onChange: (value: string) => void
  type?: string
  required?: boolean
  placeholder?: string
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <Input
        id={id}
        type={type}
        required={required}
        placeholder={placeholder}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </div>
  )
}

/// A query returning an array or a page's data, with an empty fallback.
export function useList<T>(
  queryKey: readonly unknown[],
  fetcher: () => Promise<T[]>,
) {
  return useQuery({
    queryKey,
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
