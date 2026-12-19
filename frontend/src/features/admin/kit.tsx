import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import {
  type ColumnDef,
  type PaginationState,
  type SortingState,
  useTable,
} from "@tanstack/react-table"
import { cn } from "cn"
import type * as React from "react"
import { useMemo, useState } from "react"
import { Surface } from "@/components/interface/primitives"
import {
  DataGrid,
  DataGridContainer,
  type DataGridFeatures,
  dataGridFeatures,
} from "@/components/reui/data-grid/data-grid"
import { DataGridPagination } from "@/components/reui/data-grid/data-grid-pagination"
import { DataGridScrollArea } from "@/components/reui/data-grid/data-grid-scroll-area"
import { DataGridTable } from "@/components/reui/data-grid/data-grid-table"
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
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

/// One column of a table screen.
export type Column<T> = {
  header: string
  render: (row: T) => React.ReactNode
}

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

/// A read-only ReUI data grid for simple row lists inside a section surface.
export function DataTable<T extends object>({
  columns,
  rows,
  rowKey,
  empty,
}: {
  columns: Column<T>[]
  rows: T[]
  rowKey: (row: T, index: number) => string
  empty?: string
}) {
  const { t } = useTranslation()
  const [pagination, setPagination] = useState<PaginationState>({
    pageIndex: 0,
    pageSize: 20,
  })
  const [sorting, setSorting] = useState<SortingState>([])
  const tableColumns = useMemo<ColumnDef<DataGridFeatures, T>[]>(
    () =>
      columns.map((column, index) => ({
        id: `data-table-${index}-${column.header || "actions"}`,
        header: column.header,
        cell: ({ row }) => column.render(row.original),
        enableSorting: false,
      })),
    [columns],
  )
  const table = useTable({
    features: dataGridFeatures,
    columns: tableColumns,
    data: rows,
    pageCount: Math.max(1, Math.ceil(rows.length / pagination.pageSize)),
    getRowId: (row, index) => rowKey(row, index),
    state: { pagination, sorting },
    onPaginationChange: setPagination,
    onSortingChange: setSorting,
  })

  if (rows.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        {empty ?? t("common.empty")}
      </p>
    )
  }

  return (
    <DataGrid
      table={table}
      recordCount={rows.length}
      tableClassNames={{ edgeCell: "px-3" }}
      tableLayout={{
        columnsResizable: true,
        columnsVisibility: true,
      }}
    >
      <DataGridContainer className="rounded-lg border">
        <DataGridScrollArea>
          <DataGridTable />
        </DataGridScrollArea>
      </DataGridContainer>
      <div className="flex justify-end">
        <DataGridPagination />
      </div>
    </DataGrid>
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
  placeholder,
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
  const { t } = useTranslation()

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
        <SelectValue placeholder={placeholder ?? t("common.select")} />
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
