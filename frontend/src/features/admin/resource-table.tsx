//! The shared data table: a server-paged ReUI grid with a built-in toolbar,
//! generated row actions, column visibility, and a structured advanced search
//! builder.
//!
//! The table never builds a URL. Each screen hands it a query function that
//! calls the resource's own endpoint, so pagination, search, and filters stay
//! behind that endpoint's permission, visibility, and validation rules. Screens
//! MUST memoize the `columns` array: TanStack Table v9 re-models rows whenever
//! the column array identity changes, which remounts the row DOM.

import { keepPreviousData, useQuery } from "@tanstack/react-query"
import {
  type ColumnDef,
  type ColumnSizingState,
  type ColumnVisibilityState,
  type PaginationState,
  type SortingState,
  useTable,
} from "@tanstack/react-table"
import { cn } from "cn"
import type { LucideIcon } from "lucide-react"
import {
  Check,
  Columns3,
  Eraser,
  MoreHorizontal,
  Plus,
  Search,
  SlidersHorizontal,
  X,
} from "lucide-react"
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react"
import {
  DataGrid,
  DataGridContainer,
  type DataGridFeatures,
  dataGridFeatures,
  getColumnHeaderLabel,
} from "@/components/reui/data-grid/data-grid"
import { DataGridPagination } from "@/components/reui/data-grid/data-grid-pagination"
import { DataGridScrollArea } from "@/components/reui/data-grid/data-grid-scroll-area"
import { DataGridTable } from "@/components/reui/data-grid/data-grid-table"
import { Button } from "@/components/ui/button"
import { ButtonGroup } from "@/components/ui/button-group"
import {
  Card,
  CardAction,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { errorMessage } from "@/lib/api"

import type {
  FilterGroup,
  FilterOperator,
  FilterRule,
  Page,
  PageRequest,
} from "./query"

/// One item in a row's overflow menu.
export type RowAction = {
  label: string
  onSelect: () => void
  icon: LucideIcon
  destructive?: boolean
  disabled?: boolean
}

/// One button in the table header's action button group. The table renders at
/// most one primary action: the one with an explicit `default` variant, or else
/// the first action whose label starts with New, Add, or Create. Every other
/// action renders in the neutral outline style.
export type ResourceTableAction = {
  label: string
  onClick: () => void
  icon: LucideIcon

  variant?: "default" | "outline" | "ghost" | "destructive"
  disabled?: boolean
}

/// One field the advanced search builder may filter on.
export type ResourceTableFilter = {
  key: string
  label: string
  type: "text" | "number" | "select" | "boolean" | "date"
  operators?: FilterOperator[]
  options?: { value: string; label: string }[]
  placeholder?: string
}

export type ResourceTableProps<TData extends object> = {
  title: string
  /// Renders the title for screen readers only; use it when the table is the
  /// only table under a page header that already names the screen.
  hideTitle?: boolean
  columns: ColumnDef<DataGridFeatures, TData>[]
  getRowId: (row: TData) => string
  getRowLabel?: (row: TData) => string
  queryKey: readonly unknown[]
  query: (request: PageRequest) => Promise<Page<TData>>
  rowActions?: (row: TData) => RowAction[]
  showRowActions?: boolean
  actions?: ResourceTableAction[]
  searchPlaceholder?: string
  filters?: ResourceTableFilter[]
  onFilterChange?: (filter: FilterGroup | undefined) => void
  initialPageSize?: number
  refetchInterval?: (page: Page<TData> | undefined) => number | false
  /// Cells render inline editors instead of truncated text: the grid skips
  /// cell truncation so controls keep their focus ring and popover anchors.
  editable?: boolean
  /// Replaces the interactive table body with a placeholder over blurred rows;
  /// the card header and title stay visible.
  placeholder?: ReactNode
  /// Extra controls rendered in the card header beside the table toolbar.
  headerActions?: ReactNode
}

type DraftRule = FilterRule & { id: number }

const SEARCH_DELAY_MS = 250
const ACTIONS_COLUMN_ID = "actions"
const ACTIONS_COLUMN_WIDTH = 44
const DEFAULT_TABLE_WIDTH = 960
const PAGE_SIZES = [25, 50, 100, 150, 200]
const SKELETON_ROWS = 10
const CREATE_ACTION = /^(?:New|Add|Create)\b/

/// The index of the one action the toolbar renders in the primary style.
function primaryActionIndex(actions: ResourceTableAction[]): number {
  const explicit = actions.findIndex((action) => action.variant === "default")
  if (explicit !== -1) {
    return explicit
  }

  return actions.findIndex((action) => CREATE_ACTION.test(action.label))
}

/// An icon-only toolbar control: the label is its accessible name and tooltip.
function ToolbarTooltip({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

const OPERATOR_LABELS: Record<FilterOperator, string> = {
  eq: "is",
  ne: "is not",
  contains: "contains",
  starts_with: "starts with",
  gt: ">",
  gte: "≥",
  lt: "<",
  lte: "≤",
}

const DEFAULT_OPERATORS: Record<ResourceTableFilter["type"], FilterOperator[]> =
  {
    text: ["contains", "eq", "starts_with"],
    number: ["eq", "gt", "gte", "lt", "lte"],
    date: ["eq", "gt", "gte", "lt", "lte"],
    select: ["eq", "ne"],
    boolean: ["eq", "ne"],
  }

const EMPTY_ROWS: never[] = []

function RowActions({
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
        {actions.map((action) => {
          const Icon = action.icon
          return (
            <DropdownMenuItem
              key={action.label}
              variant={action.destructive ? "destructive" : undefined}
              disabled={action.disabled}
              onClick={action.onSelect}
            >
              <Icon className="text-muted-foreground" />
              {action.label}
            </DropdownMenuItem>
          )
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function FilterValueControl({
  field,
  value,
  index,
  onChange,
}: {
  field: ResourceTableFilter
  value: string
  index: number
  onChange: (value: string) => void
}) {
  if (field.type === "select" || field.type === "boolean") {
    const options =
      field.options ??
      (field.type === "boolean"
        ? [
            { value: "true", label: "True" },
            { value: "false", label: "False" },
          ]
        : [])

    return (
      <Select value={value === "" ? undefined : value} onValueChange={onChange}>
        <SelectTrigger size="sm" aria-label={`Value ${index + 1}`}>
          <SelectValue placeholder="Select value" />
        </SelectTrigger>
        <SelectContent>
          {options.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    )
  }

  return (
    <Input
      type={
        field.type === "number"
          ? "number"
          : field.type === "date"
            ? "date"
            : "text"
      }
      aria-label={`Value ${index + 1}`}
      placeholder={field.placeholder}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      className="h-7"
    />
  )
}

/// A card-framed data grid that reads one server page at a time.
export function ResourceTable<TData extends object>({
  title,
  hideTitle = false,
  columns,
  getRowId,
  getRowLabel,
  queryKey,
  query,
  rowActions,
  showRowActions = true,
  actions,
  searchPlaceholder = "Search…",
  filters,
  onFilterChange,
  initialPageSize = 50,
  refetchInterval,
  editable = false,
  placeholder,
  headerActions,
}: ResourceTableProps<TData>) {
  const [pagination, setPagination] = useState<PaginationState>({
    pageIndex: 0,
    pageSize: initialPageSize,
  })
  const [sorting, setSorting] = useState<SortingState>([])
  const [columnVisibility, setColumnVisibility] =
    useState<ColumnVisibilityState>({})
  const [columnSizing, setColumnSizing] = useState<ColumnSizingState>({})
  const [searchOpen, setSearchOpen] = useState(false)
  const [search, setSearch] = useState("")
  const [debounced, setDebounced] = useState("")
  const [appliedFilter, setAppliedFilter] = useState<FilterGroup>({
    combinator: "and",
    rules: [],
  })
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [draftCombinator, setDraftCombinator] =
    useState<FilterGroup["combinator"]>("and")
  const [draftRules, setDraftRules] = useState<DraftRule[]>([])
  const nextDraftId = useRef(1)
  const containerRef = useRef<HTMLDivElement>(null)
  const [containerWidth, setContainerWidth] = useState(0)

  const rowActionsRef = useRef(rowActions)
  rowActionsRef.current = rowActions
  const rowLabelRef = useRef(getRowLabel)
  rowLabelRef.current = getRowLabel
  const rowIdRef = useRef(getRowId)
  rowIdRef.current = getRowId

  const filterFields = useMemo<ResourceTableFilter[]>(() => {
    if (filters) {
      return filters
    }

    return columns.flatMap((column, index) => {
      const id =
        column.id ??
        ("accessorKey" in column && typeof column.accessorKey === "string"
          ? column.accessorKey
          : `column-${index}`)
      if (id === ACTIONS_COLUMN_ID) {
        return []
      }
      const key =
        "accessorKey" in column && typeof column.accessorKey === "string"
          ? column.accessorKey
          : id

      return [
        {
          key,
          label: id.charAt(0).toUpperCase() + id.slice(1).replaceAll("_", " "),
          type: "text" as const,
        },
      ]
    })
  }, [columns, filters])

  const preparedColumns = useMemo<ColumnDef<DataGridFeatures, TData>[]>(() => {
    const next = columns.map((column, index) => {
      const id =
        column.id ??
        ("accessorKey" in column && typeof column.accessorKey === "string"
          ? column.accessorKey
          : `column-${index}`)
      const skeleton = column.meta?.skeleton ?? (
        <Skeleton className="h-4 w-24 max-w-full" />
      )
      const meta = { ...column.meta, skeleton }

      return {
        ...column,
        id,
        size: 48,
        minSize: 32,
        maxSize: Number.MAX_SAFE_INTEGER,
        meta: {
          ...meta,
          cellClassName: cn(
            column.meta?.cellClassName,
            id === ACTIONS_COLUMN_ID || editable ? undefined : "truncate",
          ),
        },
      }
    })

    if (showRowActions) {
      next.push({
        id: ACTIONS_COLUMN_ID,
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={
              rowLabelRef.current?.(row.original) ??
              rowIdRef.current(row.original)
            }
            actions={rowActionsRef.current?.(row.original) ?? []}
          />
        ),
        size: ACTIONS_COLUMN_WIDTH,
        minSize: ACTIONS_COLUMN_WIDTH,
        maxSize: ACTIONS_COLUMN_WIDTH,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
        meta: {
          skeleton: <Skeleton className="ms-auto size-7" />,
          headerClassName: "w-11 px-2",
          cellClassName: "w-11 px-2 text-right",
        },
      })
    }

    return next
  }, [columns, showRowActions, editable])

  useEffect(() => {
    const node = containerRef.current
    if (!node) {
      return
    }

    const measure = () => setContainerWidth(node.clientWidth)
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(node)

    return () => observer.disconnect()
  }, [])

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
    filter: appliedFilter.rules.length > 0 ? appliedFilter : undefined,
  }

  const result = useQuery({
    queryKey: [...queryKey, request],
    queryFn: () => query(request),
    placeholderData: keepPreviousData,
    refetchInterval: refetchInterval
      ? (query) => refetchInterval(query.state.data)
      : undefined,
  })

  const rows = result.data?.data ?? EMPTY_ROWS
  const total = result.data?.meta.total ?? 0
  const showFooter = !placeholder && (result.isLoading || total > 0)
  const tablePagination = result.isLoading
    ? { ...pagination, pageSize: Math.min(pagination.pageSize, SKELETON_ROWS) }
    : pagination

  useEffect(() => {
    const totalWidth = containerWidth > 0 ? containerWidth : DEFAULT_TABLE_WIDTH
    const hasActions = preparedColumns.some(
      (column) => column.id === ACTIONS_COLUMN_ID,
    )
    const available = Math.max(
      240,
      totalWidth - (hasActions ? ACTIONS_COLUMN_WIDTH : 0),
    )
    const dataColumns = preparedColumns.filter(
      (column) => column.id !== ACTIONS_COLUMN_ID,
    )
    const weights = dataColumns.map((column) => {
      let longest = typeof column.header === "string" ? column.header.length : 0
      const headerTitle = column.meta?.headerTitle
      if (headerTitle && headerTitle.length > longest) {
        longest = headerTitle.length
      }
      const accessor = "accessorKey" in column ? column.accessorKey : undefined
      if (typeof accessor === "string") {
        for (const row of rows) {
          const value = (row as Record<string, unknown>)[accessor]
          if (typeof value === "string" && value.length > longest) {
            longest = value.length
          }
        }
      }
      return Math.min(3, Math.max(1, longest / 24 + 1))
    })
    const totalWeight = weights.reduce((sum, weight) => sum + weight, 0) || 1
    const next: ColumnSizingState = {}
    dataColumns.forEach((column, index) => {
      const key = column.id ?? `column-${index}`
      next[key] = Math.max(
        48,
        Math.floor((available * weights[index]) / totalWeight),
      )
    })
    if (hasActions) {
      next[ACTIONS_COLUMN_ID] = ACTIONS_COLUMN_WIDTH
    }
    const dataTotal = dataColumns.reduce(
      (sum, column, index) => sum + (next[column.id ?? `column-${index}`] ?? 0),
      0,
    )
    if (dataTotal > available && dataColumns.length > 0) {
      const scale = available / dataTotal
      dataColumns.forEach((column, index) => {
        const key = column.id ?? `column-${index}`
        next[key] = Math.max(32, Math.floor((next[key] ?? 0) * scale))
      })
    }
    setColumnSizing((current) => {
      const keys = Object.keys(next)
      if (
        keys.length === Object.keys(current).length &&
        keys.every((key) => current[key] === next[key])
      ) {
        return current
      }

      return next
    })
  }, [preparedColumns, rows, containerWidth])

  const table = useTable({
    features: dataGridFeatures,
    columns: preparedColumns,
    data: rows,
    manualPagination: true,
    rowCount: total,
    autoResetPageIndex: false,
    getRowId,
    state: {
      pagination: tablePagination,
      sorting,
      columnVisibility,
      columnSizing,
    },
    onPaginationChange: setPagination,
    onSortingChange: setSorting,
    onColumnVisibilityChange: setColumnVisibility,
    onColumnSizingChange: setColumnSizing,
  })

  const createDraftRule = (field: ResourceTableFilter): DraftRule => ({
    id: nextDraftId.current++,
    field: field.key,
    op: (field.operators ?? DEFAULT_OPERATORS[field.type])[0],
    value: "",
  })

  const openAdvancedSearch = () => {
    if (appliedFilter.rules.length > 0) {
      setDraftCombinator(appliedFilter.combinator)
      setDraftRules(
        appliedFilter.rules.map((rule) => ({
          ...rule,
          id: nextDraftId.current++,
        })),
      )
    } else {
      setDraftCombinator("and")
      setDraftRules(
        filterFields.length > 0 ? [createDraftRule(filterFields[0])] : [],
      )
    }
    setAdvancedOpen(true)
  }

  const applyDraft = () => {
    const rules = draftRules
      .map((rule) => ({ ...rule, value: rule.value.trim() }))
      .filter((rule) => rule.value !== "")
      .map(({ field, op, value }) => ({ field, op, value }))
    const next = { combinator: draftCombinator, rules }

    setAppliedFilter(next)
    onFilterChange?.(rules.length > 0 ? next : undefined)
    setPagination((current) => ({ ...current, pageIndex: 0 }))
    setAdvancedOpen(false)
  }

  const clearFilters = () => {
    setDraftRules([])
    setDraftCombinator("and")
    setAppliedFilter({ combinator: "and", rules: [] })
    onFilterChange?.(undefined)
    setPagination((current) => ({ ...current, pageIndex: 0 }))
    setAdvancedOpen(false)
  }

  const updateDraftRule = (id: number, changes: Partial<DraftRule>) => {
    setDraftRules((current) =>
      current.map((rule) => (rule.id === id ? { ...rule, ...changes } : rule)),
    )
  }

  const removeDraftRule = (id: number) => {
    setDraftRules((current) => current.filter((rule) => rule.id !== id))
  }

  const removeAppliedRule = (index: number) => {
    const rules = appliedFilter.rules.filter(
      (_, position) => position !== index,
    )
    const next = { ...appliedFilter, rules }
    setAppliedFilter(next)
    onFilterChange?.(rules.length > 0 ? next : undefined)
    setPagination((current) => ({ ...current, pageIndex: 0 }))
  }

  const primaryIndex = actions ? primaryActionIndex(actions) : -1

  return (
    <DataGrid
      table={table}
      recordCount={total}
      isLoading={result.isLoading}
      loadingMode="skeleton"
      emptyMessage="This table has no data."
      tableClassNames={{
        edgeCell: "px-4",
        headerSticky: "sticky top-0 z-40 bg-background",
      }}
      tableLayout={{
        width: "fixed",
        columnsPinnable: false,
        columnsResizable: false,
        columnsMovable: true,
        columnsVisibility: true,
      }}
    >
      <Card className="w-full gap-0 py-0">
        {hideTitle && placeholder ? (
          <h2 className="sr-only">{title}</h2>
        ) : (
          <CardHeader className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
            <CardTitle className={hideTitle ? "contents" : "min-w-0"}>
              <h2 className={hideTitle ? "sr-only" : undefined}>{title}</h2>
            </CardTitle>
            {placeholder ? null : (
              <CardAction className="ms-auto flex flex-wrap items-center gap-2 self-center">
                {headerActions}
                {searchOpen ? (
                  // oxlint-disable jsx-a11y/no-autofocus -- opening the search field focuses it so the user can type immediately.
                  <Input
                    type="search"
                    autoFocus
                    aria-label={`Search ${title}`}
                    placeholder={searchPlaceholder}
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                    className="h-7 w-48"
                  />
                ) : // oxlint-enable jsx-a11y/no-autofocus
                null}
                <ButtonGroup aria-label="Table controls">
                  <ToolbarTooltip label="Search">
                    <Button
                      variant="outline"
                      size="icon-sm"
                      aria-label="Search"
                      aria-pressed={searchOpen}
                      onClick={() => setSearchOpen((current) => !current)}
                    >
                      <Search className="size-3.5" />
                    </Button>
                  </ToolbarTooltip>
                  {filterFields.length > 0 ? (
                    <Popover
                      open={advancedOpen}
                      onOpenChange={(open) => {
                        if (open) {
                          openAdvancedSearch()
                        } else {
                          setAdvancedOpen(false)
                        }
                      }}
                    >
                      <ToolbarTooltip label="Advanced search">
                        <PopoverTrigger asChild>
                          <Button
                            variant="outline"
                            size="icon-sm"
                            aria-label="Advanced search"
                          >
                            <SlidersHorizontal className="size-3.5" />
                          </Button>
                        </PopoverTrigger>
                      </ToolbarTooltip>
                      <PopoverContent
                        align="end"
                        className="w-[min(34rem,calc(100vw-2rem))] p-4"
                      >
                        <div className="flex flex-col gap-3">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <h3 className="text-sm font-medium">
                              Advanced search
                            </h3>
                            <ButtonGroup aria-label="Filter combinator">
                              <Button
                                size="xs"
                                variant={
                                  draftCombinator === "and"
                                    ? "default"
                                    : "outline"
                                }
                                onClick={() => setDraftCombinator("and")}
                              >
                                All
                              </Button>
                              <Button
                                size="xs"
                                variant={
                                  draftCombinator === "or"
                                    ? "default"
                                    : "outline"
                                }
                                onClick={() => setDraftCombinator("or")}
                              >
                                Any
                              </Button>
                            </ButtonGroup>
                          </div>

                          {draftRules.map((rule, index) => {
                            const field =
                              filterFields.find(
                                (entry) => entry.key === rule.field,
                              ) ?? filterFields[0]
                            if (!field) {
                              return null
                            }
                            const operators =
                              field.operators ?? DEFAULT_OPERATORS[field.type]

                            return (
                              <div
                                key={rule.id}
                                className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.2fr)_auto]"
                              >
                                <Select
                                  value={rule.field}
                                  onValueChange={(value) => {
                                    const nextField =
                                      filterFields.find(
                                        (entry) => entry.key === value,
                                      ) ?? field
                                    const nextOperators =
                                      nextField.operators ??
                                      DEFAULT_OPERATORS[nextField.type]
                                    updateDraftRule(rule.id, {
                                      field: value,
                                      op: nextOperators[0],
                                      value: "",
                                    })
                                  }}
                                >
                                  <SelectTrigger
                                    size="sm"
                                    aria-label={`Field ${index + 1}`}
                                  >
                                    <SelectValue />
                                  </SelectTrigger>
                                  <SelectContent>
                                    {filterFields.map((entry) => (
                                      <SelectItem
                                        key={entry.key}
                                        value={entry.key}
                                      >
                                        {entry.label}
                                      </SelectItem>
                                    ))}
                                  </SelectContent>
                                </Select>

                                <Select
                                  value={rule.op}
                                  onValueChange={(value) =>
                                    updateDraftRule(rule.id, {
                                      op: value as FilterOperator,
                                    })
                                  }
                                >
                                  <SelectTrigger
                                    size="sm"
                                    aria-label={`Operator ${index + 1}`}
                                  >
                                    <SelectValue />
                                  </SelectTrigger>
                                  <SelectContent>
                                    {operators.map((operator) => (
                                      <SelectItem
                                        key={operator}
                                        value={operator}
                                      >
                                        {OPERATOR_LABELS[operator]}
                                      </SelectItem>
                                    ))}
                                  </SelectContent>
                                </Select>

                                <FilterValueControl
                                  field={field}
                                  value={rule.value}
                                  index={index}
                                  onChange={(value) =>
                                    updateDraftRule(rule.id, { value })
                                  }
                                />

                                <Button
                                  variant="ghost"
                                  size="icon-sm"
                                  aria-label={`Remove rule ${index + 1}`}
                                  onClick={() => removeDraftRule(rule.id)}
                                >
                                  <X className="size-4" />
                                </Button>
                              </div>
                            )
                          })}

                          <Button
                            variant="outline"
                            size="sm"
                            className="w-fit border-dashed"
                            onClick={() => {
                              const first = filterFields[0]
                              if (first) {
                                setDraftRules((current) => [
                                  ...current,
                                  createDraftRule(first),
                                ])
                              }
                            }}
                          >
                            <Plus className="size-3.5" />
                            Add rule
                          </Button>

                          <div className="flex items-center justify-between gap-2">
                            <Button
                              variant="ghost"
                              size="sm"
                              onClick={clearFilters}
                            >
                              <Eraser className="size-3.5" />
                              Clear
                            </Button>
                            <div className="flex items-center gap-2">
                              <Button
                                variant="outline"
                                size="sm"
                                onClick={() => setAdvancedOpen(false)}
                              >
                                <X className="size-3.5" />
                                Cancel
                              </Button>
                              <Button size="sm" onClick={applyDraft}>
                                <Check className="size-3.5" />
                                Apply filters
                              </Button>
                            </div>
                          </div>
                        </div>
                      </PopoverContent>
                    </Popover>
                  ) : null}
                  <DropdownMenu>
                    <ToolbarTooltip label="Columns">
                      <DropdownMenuTrigger asChild>
                        <Button
                          variant="outline"
                          size="icon-sm"
                          aria-label="Columns"
                        >
                          <Columns3 className="size-3.5" />
                        </Button>
                      </DropdownMenuTrigger>
                    </ToolbarTooltip>
                    <DropdownMenuContent align="end">
                      <DropdownMenuLabel>Columns</DropdownMenuLabel>
                      {table
                        .getAllColumns()
                        .filter((column) => column.getCanHide())
                        .map((column) => {
                          const raw = getColumnHeaderLabel(column)
                          const label =
                            raw === column.id
                              ? raw.charAt(0).toUpperCase() +
                                raw.slice(1).replaceAll("_", " ")
                              : raw

                          return (
                            <DropdownMenuCheckboxItem
                              key={column.id}
                              checked={column.getIsVisible()}
                              onSelect={(event) => event.preventDefault()}
                              onCheckedChange={(value) =>
                                column.toggleVisibility(!!value)
                              }
                            >
                              {label}
                            </DropdownMenuCheckboxItem>
                          )
                        })}
                    </DropdownMenuContent>
                  </DropdownMenu>
                </ButtonGroup>
                {actions && actions.length > 0 ? (
                  <ButtonGroup aria-label="Table actions">
                    {actions.map((action, index) => {
                      const Icon = action.icon
                      const variant =
                        index === primaryIndex
                          ? "default"
                          : action.variant === "default"
                            ? "outline"
                            : (action.variant ?? "outline")
                      return (
                        <Button
                          key={action.label}
                          variant={variant}
                          size="sm"
                          disabled={action.disabled}
                          onClick={action.onClick}
                        >
                          <Icon className="size-3.5" />
                          {action.label}
                        </Button>
                      )
                    })}
                  </ButtonGroup>
                ) : null}
              </CardAction>
            )}
          </CardHeader>
        )}
        {appliedFilter.rules.length > 0 ? (
          <div className="flex flex-wrap items-center gap-2 px-4 pb-3">
            {appliedFilter.rules.map((rule, index) => {
              const field = filterFields.find(
                (entry) => entry.key === rule.field,
              )
              const label = `${field?.label ?? rule.field} ${OPERATOR_LABELS[rule.op]} ${rule.value}`
              return (
                <span
                  key={`${rule.field}-${rule.op}-${rule.value}`}
                  className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-xs"
                >
                  <span>{label}</span>
                  <button
                    type="button"
                    aria-label={`Remove filter ${label}`}
                    className="text-muted-foreground hover:text-foreground"
                    onClick={() => removeAppliedRule(index)}
                  >
                    <X className="size-3" />
                  </button>
                </span>
              )
            })}
            <Button variant="ghost" size="xs" onClick={clearFilters}>
              <Eraser className="size-3" />
              Clear all
            </Button>
          </div>
        ) : null}
        {result.error ? (
          <p role="alert" className="px-4 text-sm text-destructive">
            {errorMessage(result.error)}
          </p>
        ) : null}
        <div ref={containerRef} className="relative grid w-full min-w-0">
          {placeholder ? (
            <>
              <div
                aria-hidden
                data-slot="table-placeholder"
                className="pointer-events-none col-start-1 row-start-1 opacity-60 blur-sm select-none"
              >
                <DataGridContainer className="border-y">
                  <DataGridScrollArea
                    orientation="vertical"
                    className="[&_[data-slot=scroll-area-viewport]]:overflow-x-hidden"
                  >
                    <DataGridTable />
                  </DataGridScrollArea>
                </DataGridContainer>
              </div>
              <div className="col-start-1 row-start-1 flex min-h-48 items-center justify-center p-4">
                {placeholder}
              </div>
            </>
          ) : (
            <DataGridContainer className={showFooter ? "border-y" : "border-t"}>
              <DataGridScrollArea
                orientation="vertical"
                className="[&_[data-slot=scroll-area-viewport]]:overflow-x-hidden"
              >
                <DataGridTable />
              </DataGridScrollArea>
            </DataGridContainer>
          )}
        </div>
        {showFooter ? (
          <CardFooter className="border-none bg-transparent! px-4 py-2.5">
            <DataGridPagination
              sizes={PAGE_SIZES}
              allowCustomSize
              className="w-full py-0"
            />
          </CardFooter>
        ) : null}
      </Card>
    </DataGrid>
  )
}
