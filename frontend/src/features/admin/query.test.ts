import { describe, expect, it } from "vitest"
import { clientPage } from "@/features/admin/query"

const rows = [
  { id: "1", name: "Alpha" },
  { id: "2", name: "Beta" },
  { id: "3", name: "Alpine" },
]

describe("clientPage", () => {
  it("searches the label and returns the requested page with its total", () => {
    const page = clientPage(
      rows,
      { page: 2, perPage: 1, search: "al" },
      (row) => row.name,
    )

    expect(page.data).toEqual([{ id: "3", name: "Alpine" }])
    expect(page.meta).toEqual({ page: 2, per_page: 1, total: 2 })
  })

  it("applies structured filters before searching", () => {
    const page = clientPage(
      rows,
      {
        page: 1,
        perPage: 10,
        filter: {
          combinator: "and",
          rules: [{ field: "name", op: "eq", value: "beta" }],
        },
      },
      (row) => row.name,
    )

    expect(page.data.map((row) => row.id)).toEqual(["2"])
  })

  it("returns an empty page when the offset is past the matches", () => {
    const page = clientPage(rows, { page: 3, perPage: 10 }, (row) => row.name)

    expect(page.data).toEqual([])
    expect(page.meta.total).toBe(3)
  })
})
