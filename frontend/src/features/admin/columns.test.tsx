import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import { tableColumns } from "@/features/admin/columns"

type Row = { name: string; size: number }

describe("tableColumns", () => {
  it("builds primary and secondary columns with the shared defaults", () => {
    const columns = tableColumns<Row>([
      {
        id: "name",
        title: "Name",
        primary: true,
        sorting: true,
        accessorKey: "name",
        cell: (row) => <span className="font-medium">{row.name}</span>,
      },
      {
        id: "size",
        title: "Size",
        cell: (row) => row.size,
      },
    ])

    expect(columns[0]).toMatchObject({
      id: "name",
      accessorKey: "name",
      minSize: 140,
      enableSorting: true,
      enableHiding: false,
      enableResizing: true,
    })
    expect(columns[1]).toMatchObject({
      id: "size",
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    })
  })

  it("renders the cell with the row itself", () => {
    const [column] = tableColumns<Row>([
      {
        id: "name",
        title: "Name",
        cell: (row) => <span className="font-medium">{row.name}</span>,
      },
    ])

    const cell = column.cell as (context: {
      row: { original: Row }
    }) => React.ReactNode

    render(cell({ row: { original: { name: "Alpha", size: 1 } } }))

    expect(screen.getByText("Alpha")).toHaveClass("font-medium")
  })
})
