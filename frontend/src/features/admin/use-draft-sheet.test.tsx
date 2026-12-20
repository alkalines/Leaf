import { act, renderHook } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"

describe("useDraftSheet", () => {
  it("opens with a draft, tracks edits, and resets on close", () => {
    const { result } = renderHook(() => useDraftSheet({ name: "" }))

    expect(result.current.open).toBe(false)

    act(() => result.current.openSheet())
    expect(result.current.open).toBe(true)
    expect(result.current.draft).toEqual({ name: "" })

    act(() => result.current.setDraft({ name: "pool-a" }))
    expect(result.current.draft).toEqual({ name: "pool-a" })

    act(() => result.current.closeSheet())
    expect(result.current.open).toBe(false)
    expect(result.current.draft).toEqual({ name: "" })
  })

  it("opens with an explicit initial draft", () => {
    const { result } = renderHook(() => useDraftSheet({ name: "" }))

    act(() => result.current.openSheet({ name: "existing" }))

    expect(result.current.draft).toEqual({ name: "existing" })
  })
})
