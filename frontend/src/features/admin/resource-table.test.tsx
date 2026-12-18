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
  it("requests the first server page with the default size and renders the rows", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 50, total: 41 },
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
    expect(url.searchParams.get("per_page")).toBe("50")
    expect(screen.getByText("1 - 41 of 41")).toBeInTheDocument()
  })

  it("shows skeleton rows and pagination placeholders while the first page loads", async () => {
    let resolve: (response: Response) => void = () => {}
    const pending = new Promise<Response>((done) => {
      resolve = done
    })
    panel.on("GET /api/v1/things", () => pending)

    renderTable()

    await waitFor(() => {
      expect(
        document.querySelectorAll('tbody [data-slot="skeleton"]').length,
      ).toBeGreaterThan(0)
    })
    expect(screen.queryByTitle("Loading")).not.toBeInTheDocument()
    expect(
      document.querySelector(
        '[data-slot="data-grid-pagination"] [data-slot="skeleton"]',
      ),
    ).not.toBeNull()

    resolve(
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )
    expect(await screen.findByText("Alpha")).toBeInTheDocument()
  })

  it("offers the standard page sizes and a custom size", async () => {
    panel.on("GET /api/v1/things", () =>
      json({ data: [], meta: { page: 1, per_page: 50, total: 0 } }),
    )
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    await userEvent.click(
      screen.getByRole("combobox", { name: "Rows per page" }),
    )
    const options = screen
      .getAllByRole("option")
      .map((item) => item.textContent)
    expect(options).toEqual(["25", "50", "100", "150", "200", "Custom"])
  })

  it("applies a custom page size", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    await userEvent.click(
      screen.getByRole("combobox", { name: "Rows per page" }),
    )
    await userEvent.click(screen.getByRole("option", { name: "Custom" }))
    const input = await screen.findByRole("spinbutton", {
      name: "Custom rows per page",
    })
    await userEvent.clear(input)
    await userEvent.type(input, "75{Enter}")

    await waitFor(() => {
      expect(panel.calls.some((call) => call.url.includes("per_page=75"))).toBe(
        true,
      )
    })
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

  it("pins the actions column to the right and stretches a data column", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    const actionsHeader = document.querySelector('th[data-col-id="actions"]')
    expect(actionsHeader?.getAttribute("data-pinned")).toBe("end")
    const table = document.querySelector<HTMLTableElement>(
      'table[data-slot="data-grid-table"]',
    )
    expect(table?.style.getPropertyValue("--col-name-size")).toContain(
      "var(--data-grid-fill",
    )
  })
})
