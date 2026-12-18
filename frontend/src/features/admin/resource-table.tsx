//! The administration data table: a server-paged ReUI grid with a search
//! toolbar and a per-row overflow menu.
//!
//! The table never builds a URL. Each screen hands it a query function that
//! calls the resource's own endpoint, so pagination and search stay behind that
//! endpoint's permission and visibility checks. Screens MUST memoize the
//! `columns` array: TanStack Table v9 re-models rows whenever the column array
//! identity changes, which remounts the row DOM.

import { keepPreviousData, useQuery } from "@tanstack/react-query"
import {
  type ColumnDef,
  type ColumnPinningState,
  type PaginationState,
  type SortingState,
  useTable,
} from "@tanstack/react-table"
import { cn } from "cn"
import { MoreHorizontal, Search } from "lucide-react"
import type { ReactNode } from "react"
import { useEffect, useMemo, useState } from "react"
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
import {
  Card,
  CardAction,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import type { Page, PageRequest } from "./query"

/// One item in a row's overflow menu.
export type RowAction = {
  label: string
  onSelect: () => void
  destructive?: boolean
  disabled?: boolean
}

/// Overflow menu at the end of a table row.
export function RowActions({
  label,
  actions,
}: {
  label: string
  actions: RowAction[]
}) {
  if (actions.length === 0) {
    return null
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`Actions for ${label}`}
        >
          <MoreHorizontal className="size-4" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {actions.map((action) => (
          <DropdownMenuItem
            key={action.label}
            variant={action.destructive ? "destructive" : undefined}
            disabled={action.disabled}
            onClick={action.onSelect}
          >
            {action.label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

export type ResourceTableProps<TData extends object> = {
  title: string
  description?: string
  columns: ColumnDef<DataGridFeatures, TData>[]
  getRowId: (row: TData) => string
  queryKey: readonly unknown[]
  query: (request: PageRequest) => Promise<Page<TData>>
  actions?: ReactNode
  searchPlaceholder?: string
  empty?: string
  initialPageSize?: number
  refetchInterval?: (page: Page<TData> | undefined) => number | false
}

const SEARCH_DELAY_MS = 250

const ACTIONS_COLUMN_ID = "actions"
const ACTIONS_COLUMN_SIZE = 64
const PAGE_SIZES = [25, 50, 100, 150, 200]
const SKELETON_ROWS = 10
/// A card-framed data grid that reads one server page at a time.
export function ResourceTable<TData extends object>({
  title,
  description,
  columns,
  getRowId,
  queryKey,
  query,
  actions,
  searchPlaceholder = "Search…",
  empty = "Nothing yet.",
  initialPageSize = 50,
  refetchInterval,
}: ResourceTableProps<TData>) {
  const [pagination, setPagination] = useState<PaginationState>({
    pageIndex: 0,
    pageSize: initialPageSize,
  })
  const hasActionsColumn = columns.some(
    (column) => column.id === ACTIONS_COLUMN_ID,
  )
  const [columnPinning, setColumnPinning] = useState<ColumnPinningState>({
    start: [],
    end: hasActionsColumn ? [ACTIONS_COLUMN_ID] : [],
  })
  const preparedColumns = useMemo<ColumnDef<DataGridFeatures, TData>[]>(() => {
    const firstDataIndex = columns.findIndex(
      (column) => column.id !== ACTIONS_COLUMN_ID,
    )

    return columns.map((column, index) => {
      const skeleton = column.meta?.skeleton ?? (
        <Skeleton
          className={
            column.id === ACTIONS_COLUMN_ID
              ? "ms-auto size-7"
              : "h-4 w-24 max-w-full"
          }
        />
      )
      const meta = { ...column.meta, skeleton }

      if (column.id === ACTIONS_COLUMN_ID) {
        return {
          ...column,
          size: ACTIONS_COLUMN_SIZE,
          minSize: ACTIONS_COLUMN_SIZE,
          maxSize: ACTIONS_COLUMN_SIZE,
          meta: {
            ...meta,
            cellClassName: cn(column.meta?.cellClassName, "text-right"),
          },
        }
      }

      if (index === firstDataIndex) {
        return {
          ...column,
          meta: { ...meta, fillWidth: true },
        }
      }

      return { ...column, meta }
    })
  }, [columns])
  const [sorting, setSorting] = useState<SortingState>([])
  const [search, setSearch] = useState("")
  const [debounced, setDebounced] = useState("")

  useEffect(() => {
    const trimmed = search.trim()
    if (trimmed === debounced) {
      return
    }

    const timer = setTimeout(() => {
      setDebounced(trimmed)
      setPagination((current) => ({ ...current, pageIndex: 0 }))
    }, SEARCH_DELAY_MS)

    return () => clearTimeout(timer)
  }, [search, debounced])

  const request: PageRequest = {
    page: pagination.pageIndex + 1,
    perPage: pagination.pageSize,
    search: debounced,
  }

  const result = useQuery({
    queryKey: [...queryKey, request],
    queryFn: () => query(request),
    placeholderData: keepPreviousData,
    refetchInterval: refetchInterval
      ? (query) => refetchInterval(query.state.data)
      : undefined,
  })

  const rows = result.data?.data ?? []
  const total = result.data?.meta.total ?? 0
  const tablePagination = result.isLoading
    ? { ...pagination, pageSize: Math.min(pagination.pageSize, SKELETON_ROWS) }
    : pagination
  const showEmpty =
    !result.isLoading &&
    !result.isFetching &&
    !result.error &&
    rows.length === 0

  const table = useTable({
    features: dataGridFeatures,
    columns: preparedColumns,
    data: rows,
    manualPagination: true,
    rowCount: total,
    autoResetPageIndex: false,
    getRowId,
    state: { pagination: tablePagination, sorting, columnPinning },
    onPaginationChange: setPagination,
    onSortingChange: setSorting,
    onColumnPinningChange: setColumnPinning,
  })

  return (
    <DataGrid
      table={table}
      recordCount={total}
      isLoading={result.isLoading}
      loadingMode="skeleton"
      tableClassNames={{ edgeCell: "px-4" }}
      tableLayout={{
        columnsPinnable: true,
        columnsResizable: true,
        columnsMovable: true,
        columnsVisibility: true,
      }}
    >
      <Card className="w-full gap-0 py-0">
        <CardHeader className="flex items-center justify-between gap-3 px-4 py-3.5">
          <div className="flex flex-col gap-0.5">
            <CardTitle>
              <h2>{title}</h2>
            </CardTitle>
            {description ? (
              <CardDescription>{description}</CardDescription>
            ) : null}
          </div>
          <CardAction className="flex items-center gap-2 self-center">
            <div className="relative">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                type="search"
                aria-label={`Search ${title}`}
                placeholder={searchPlaceholder}
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                className="w-56 pl-8"
              />
            </div>
            {actions}
          </CardAction>
        </CardHeader>
        {result.error ? (
          <p role="alert" className="px-4 text-sm text-destructive">
            {errorMessage(result.error)}
          </p>
        ) : null}
        {showEmpty ? (
          <p className="px-4 text-sm text-muted-foreground">{empty}</p>
        ) : (
          <DataGridContainer className="border-y">
            <DataGridScrollArea>
              <DataGridTable />
            </DataGridScrollArea>
          </DataGridContainer>
        )}
        {result.isLoading || total > 0 ? (
          <CardFooter className="border-none bg-transparent! px-4 py-2.5">
            <DataGridPagination
              sizes={PAGE_SIZES}
              allowCustomSize
              className="py-0"
            />
          </CardFooter>
        ) : null}
      </Card>
    </DataGrid>
  )
}
