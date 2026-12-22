import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import { FormSheet } from "./form-sheet"

describe("FormSheet", () => {
  it("names the record it acts on and describes the dialog with it", () => {
    render(
      <FormSheet
        open
        onOpenChange={() => {}}
        title="Resize volume"
        target="data-1"
        submitLabel="Resize"
        onSubmit={() => {}}
      >
        <input aria-label="Size" />
      </FormSheet>,
    )

    expect(
      screen.getByRole("dialog", { name: "Resize volume" }),
    ).toHaveAccessibleDescription("data-1")
  })
})
