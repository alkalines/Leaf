import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { Download, Pencil, Plus, Trash2 } from "lucide-react"
import { beforeEach, describe, expect, it } from "vitest"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { installPanel, json, type Panel } from "@/test/panel"
import { fetchPage } from "./query"
import { ResourceTable, type ResourceTableProps } from "./resource-table"

let panel: Panel

type Row = { id: string; name: string; status: string }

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
    accessorKey: "status",
    id: "status",
    header: ({ column }) => (
      <DataGridColumnHeader title="Status" column={column} visibility />
    ),
    cell: ({ row }) => row.original.status,
  },
]

const rowActions = () => [
  { label: "Edit", icon: Pencil, onSelect: () => {} },
  { label: "Delete", icon: Trash2, onSelect: () => {}, destructive: true },
]

function renderTable(overrides: Partial<ResourceTableProps<Row>> = {}) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })

  return render(
    <QueryClientProvider client={queryClient}>
      <ResourceTable
        title="Things"
        columns={columns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["things"]}
        query={(request) => fetchPage<Row>("/api/v1/things", request)}
        rowActions={rowActions}
        {...overrides}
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
        data: [{ id: "1", name: "Alpha", status: "active" }],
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
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )
    expect(await screen.findByText("Alpha")).toBeInTheDocument()
  })

  it("offers the standard page sizes and a custom size", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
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
        data: [{ id: "1", name: "Alpha", status: "active" }],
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

  it("shows the empty message in the table body and hides the footer", async () => {
    panel.on("GET /api/v1/things", () =>
      json({ data: [], meta: { page: 1, per_page: 50, total: 0 } }),
    )

    renderTable()

    const message = await screen.findByText("This table has no data.")
    const table = screen.getByRole("table")
    expect(
      within(table).getByText("This table has no data."),
    ).toBeInTheDocument()
    expect(message).toBeInTheDocument()
    expect(
      screen.queryByRole("combobox", { name: "Rows per page" }),
    ).not.toBeInTheDocument()
  })

  it("reveals the search input from the toolbar button and sends the term", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    expect(screen.queryByRole("searchbox")).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Search" }))
    await userEvent.type(screen.getByRole("searchbox"), "alp")

    await waitFor(() => {
      const searched = panel.calls.find((call) =>
        call.url.includes("search=alp"),
      )
      expect(searched).toBeDefined()
    })
  })

  it("generates the overflow menu column without a pinned separator", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    const actionsHeader = document.querySelector('th[data-col-id="actions"]')
    expect(actionsHeader?.getAttribute("data-pinned")).toBeNull()

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Alpha" }),
    )
    const items = screen.getAllByRole("menuitem")
    expect(items.map((item) => item.textContent)).toEqual(["Edit", "Delete"])
    for (const item of items) {
      expect(item.querySelector("svg")).not.toBeNull()
    }
  })

  it("disables the overflow column when asked", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({ showRowActions: false })
    await screen.findByText("Alpha")

    expect(document.querySelector('th[data-col-id="actions"]')).toBeNull()
    expect(
      screen.queryByRole("button", { name: "Actions for Alpha" }),
    ).not.toBeInTheDocument()
  })

  it("toggles a column from the columns menu", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("Alpha")

    await userEvent.click(screen.getByRole("button", { name: "Columns" }))
    await userEvent.click(
      screen.getByRole("menuitemcheckbox", { name: "Status" }),
    )

    expect(document.querySelector('th[data-col-id="status"]')).toBeNull()
  })

  it("renders the toolbar controls as icon-only buttons in their own group", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({
      actions: [{ label: "Add thing", icon: Plus, onClick: () => {} }],
    })
    await screen.findByText("Alpha")

    const controls = screen.getByRole("group", { name: "Table controls" })
    for (const name of ["Search", "Advanced search", "Columns"]) {
      const button = within(controls).getByRole("button", { name })
      expect(button.textContent?.trim()).toBe("")
      expect(button.querySelector("svg")).not.toBeNull()
    }
    expect(
      within(controls).queryByRole("button", { name: "Add thing" }),
    ).not.toBeInTheDocument()
  })

  it("renders header actions in their own group with the first create action primary", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({
      actions: [
        { label: "Export", icon: Download, onClick: () => {} },
        { label: "Add thing", icon: Plus, onClick: () => {} },
        { label: "Create other", icon: Plus, onClick: () => {} },
      ],
    })
    await screen.findByText("Alpha")

    const group = screen.getByRole("group", { name: "Table actions" })
    expect(
      within(group).queryByRole("button", { name: "Search" }),
    ).not.toBeInTheDocument()
    const variants = ["Export", "Add thing", "Create other"].map((name) =>
      within(group).getByRole("button", { name }).getAttribute("data-variant"),
    )
    expect(variants).toEqual(["outline", "default", "outline"])
    expect(
      within(group)
        .getByRole("button", { name: "Export" })
        .querySelector("svg"),
    ).not.toBeNull()
  })

  it("lets an explicit primary action win and renders only one primary", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({
      actions: [
        { label: "Add rule", icon: Plus, onClick: () => {} },
        {
          label: "Save",
          icon: Download,
          onClick: () => {},
          variant: "default",
        },
        {
          label: "Apply",
          icon: Download,
          onClick: () => {},
          variant: "default",
        },
      ],
    })
    await screen.findByText("Alpha")

    const group = screen.getByRole("group", { name: "Table actions" })
    const variants = ["Add rule", "Save", "Apply"].map((name) =>
      within(group).getByRole("button", { name }).getAttribute("data-variant"),
    )
    expect(variants).toEqual(["outline", "default", "outline"])
  })

  it("keeps a hidden title as the accessible heading only", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({ hideTitle: true })
    await screen.findByText("Alpha")

    const heading = screen.getByRole("heading", { name: "Things" })
    expect(heading).toHaveClass("sr-only")
  })

  it("sends advanced search rules as a structured filter and resets the page", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({
      filters: [
        {
          key: "status",
          label: "Status",
          type: "select",
          options: [
            { value: "active", label: "Active" },
            { value: "disabled", label: "Disabled" },
          ],
        },
        { key: "name", label: "Name", type: "text" },
      ],
    })
    await screen.findByText("Alpha")

    await userEvent.click(
      screen.getByRole("button", { name: "Advanced search" }),
    )
    const dialog = await screen.findByRole("dialog")
    await userEvent.click(
      within(dialog).getByRole("combobox", { name: "Field 1" }),
    )
    await userEvent.click(await screen.findByRole("option", { name: "Status" }))
    await userEvent.click(
      within(dialog).getByRole("combobox", { name: "Value 1" }),
    )
    await userEvent.click(await screen.findByRole("option", { name: "Active" }))
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Apply filters" }),
    )

    await waitFor(() => {
      const filtered = panel.calls.find((call) => {
        const url = new URL(call.url)
        return url.searchParams.get("filter") !== null
      })
      expect(filtered).toBeDefined()
      const url = new URL(filtered?.url ?? "")
      expect(JSON.parse(url.searchParams.get("filter") ?? "{}")).toEqual({
        combinator: "and",
        rules: [{ field: "status", op: "eq", value: "active" }],
      })
      expect(url.searchParams.get("page")).toBe("1")
    })

    expect(screen.getByText("Status is active")).toBeInTheDocument()
  })

  it("skips cell truncation when the table is editable", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [{ id: "1", name: "Alpha", status: "active" }],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable({ editable: true })
    await screen.findByText("Alpha")

    const cell = document.querySelector("tbody td")
    expect(cell?.className).not.toContain("truncate")
  })

  it("does not scroll horizontally and truncates long cells", async () => {
    panel.on("GET /api/v1/things", () =>
      json({
        data: [
          {
            id: "1",
            name: "A very long value that should truncate",
            status: "active",
          },
        ],
        meta: { page: 1, per_page: 50, total: 1 },
      }),
    )

    renderTable()
    await screen.findByText("A very long value that should truncate")

    expect(
      document.querySelector(
        '[data-slot="data-grid-scrollbar"][data-orientation="horizontal"]',
      ),
    ).toBeNull()
    const cell = document.querySelector("tbody td")
    expect(cell?.className).toContain("truncate")
  })
})
