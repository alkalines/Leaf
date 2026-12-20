//! The shared data-grid column factory: one place that renders the column
//! header and applies the table's defaults for sorting, hiding, and resizing.

import type { ColumnDef, RowData } from "@tanstack/react-table"
import type { ReactNode } from "react"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"

export type TableColumn<T> = {
  id: string
  title: string
  cell: (row: T) => ReactNode
  accessorKey?: string
  /// The identity column: always visible, resizable, and at least 140px wide.
  primary?: boolean
  sorting?: boolean
  hideable?: boolean
  resizable?: boolean
  minSize?: number
}

/// Build one column from its title and cell. A primary column stays visible
/// and resizable; every other column is hidden-able and fixed width unless it
/// says otherwise.
export function tableColumn<T extends RowData>({
  id,
  title,
  cell,
  accessorKey,
  primary = false,
  sorting = false,
  hideable,
  resizable,
  minSize,
}: TableColumn<T>): ColumnDef<DataGridFeatures, T> {
  return {
    ...(accessorKey === undefined ? {} : { accessorKey }),
    id,
    header: ({ column }) => (
      <DataGridColumnHeader title={title} column={column} visibility />
    ),
    cell: ({ row }) => cell(row.original),
    ...(primary || minSize !== undefined
      ? { minSize: minSize ?? (primary ? 140 : undefined) }
      : {}),
    enableSorting: sorting,
    enableHiding: hideable ?? !primary,
    enableResizing: resizable ?? primary,
  } as ColumnDef<DataGridFeatures, T>
}

/// Build a screen's column list from the shared column options.
export function tableColumns<T extends RowData>(
  definitions: TableColumn<T>[],
): ColumnDef<DataGridFeatures, T>[] {
  return definitions.map(tableColumn)
}
