import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { installPanel, json, type Panel } from "@/test/panel"
import { fetchPage } from "./query"
import { ResourceTable, RowActions } from "./resource-table"

let panel: Panel

type Row = { id: string; name: string }

const columns: ColumnDef<DataGridFeatures, Row>[] = [
  {
    accessorKey: "name",
    id: "name",
    header: ({ column }) => (
      <DataGridColumnHeader title="Name" column={column} visibility />
    ),
    cell: ({ row }) => row.original.name,
  },
  {
    id: "actions",
    header: () => null,
    cell: ({ row }) => (
      <RowActions
        label={row.original.name}
        actions={[
          { label: "Edit", onSelect: () => {} },
          { label: "Delete", onSelect: () => {}, destructive: true },
        ]}
      />
    ),
  },
]

function renderTable() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })

  return render(
    <QueryClientProvider client={queryClient}>
      <ResourceTable
        title="Things"
        description="A paged list."
        columns={columns}
        getRowId={(row) => row.id}
        queryKey={["things"]}
        query={(request) => fetchPage<Row>("/api/v1/things", request)}
      />
    </QueryClientProvider>,
  )
}

beforeEach(() => {
  panel = installPanel()
})

describe("the resource table", () => {
  it("requests the first server page and renders the returned rows", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 20, total: 41 },
      }),
    )

    renderTable()

    expect(await screen.findByText("Alpha")).toBeInTheDocument()
    const request = panel.calls.find(
      (call) => call.method === "GET" && call.url.includes("/api/v1/things"),
    )
    expect(request).toBeDefined()
    const url = new URL(request?.url ?? "")
    expect(url.searchParams.get("page")).toBe("1")
    expect(url.searchParams.get("per_page")).toBe("20")
  })

  it("sends the search term to the endpoint", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 20, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    await userEvent.type(screen.getByRole("searchbox"), "alp")

    await waitFor(() => {
      const searched = panel.calls.find((call) =>
        call.url.includes("search=alp"),
      )
      expect(searched).toBeDefined()
    })
  })

  it("opens a row overflow menu with Delete last", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 20, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Alpha" }),
    )

    const items = screen.getAllByRole("menuitem")
    expect(items.map((item) => item.textContent)).toEqual(["Edit", "Delete"])
  })
})
