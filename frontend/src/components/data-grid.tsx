import {
  type ColumnDef,
  type PaginationState,
  type SortingState,
  useTable,
} from "@tanstack/react-table"
import type { ReactNode } from "react"
import { useState } from "react"
import {
  DataGrid,
  DataGridContainer,
  type DataGridFeatures,
  dataGridFeatures,
} from "@/components/reui/data-grid/data-grid"
import { DataGridPagination } from "@/components/reui/data-grid/data-grid-pagination"
import { DataGridScrollArea } from "@/components/reui/data-grid/data-grid-scroll-area"
import { DataGridTable } from "@/components/reui/data-grid/data-grid-table"
import {
  Card,
  CardAction,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"

export type DataGridCardProps<TData extends object> = {
  title: string
  description?: string
  actions?: ReactNode
  columns: ColumnDef<DataGridFeatures, TData>[]
  data: TData[]
  getRowId: (row: TData) => string
  initialPageSize?: number
}

/// Reusable card-framed data grid: a titled card with an optional action,
/// sortable and resizable columns, and pagination. Screens supply the columns
/// and rows; the grid owns the table state.
export function DataGridCard<TData extends object>({
  title,
  description,
  actions,
  columns,
  data,
  getRowId,
  initialPageSize = 10,
}: DataGridCardProps<TData>) {
  const [pagination, setPagination] = useState<PaginationState>({
    pageIndex: 0,
    pageSize: initialPageSize,
  })
  const [sorting, setSorting] = useState<SortingState>([])
  const [columnOrder, setColumnOrder] = useState<string[]>(() =>
    columns
      .map((column) => column.id)
      .filter((id): id is string => Boolean(id)),
  )

  const table = useTable({
    features: dataGridFeatures,
    columns,
    data,
    pageCount: Math.max(1, Math.ceil(data.length / pagination.pageSize)),
    getRowId,
    state: { pagination, sorting, columnOrder },
    onPaginationChange: setPagination,
    onSortingChange: setSorting,
    onColumnOrderChange: setColumnOrder,
  })

  return (
    <DataGrid
      table={table}
      recordCount={data.length}
      tableClassNames={{ edgeCell: "px-5" }}
      tableLayout={{
        columnsPinnable: true,
        columnsResizable: true,
        columnsMovable: true,
        columnsVisibility: true,
      }}
    >
      <Card className="w-full gap-3 py-3.5">
        <CardHeader className="flex items-center justify-between gap-3 px-3.5">
          <div className="flex flex-col gap-0.5">
            <CardTitle>
              <h2>{title}</h2>
            </CardTitle>
            {description ? (
              <CardDescription>{description}</CardDescription>
            ) : null}
          </div>
          {actions ? (
            <CardAction className="self-center">{actions}</CardAction>
          ) : null}
        </CardHeader>
        <DataGridContainer className="border-y">
          <DataGridScrollArea>
            <DataGridTable />
          </DataGridScrollArea>
        </DataGridContainer>
        <CardFooter className="border-none bg-transparent! px-3.5 py-0">
          <DataGridPagination />
        </CardFooter>
      </Card>
    </DataGrid>
  )
}
