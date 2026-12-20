import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"

describe("StatusBadge", () => {
  it("renders the label with the tone variant", () => {
    render(<StatusBadge tone={activeStatusTone(true)}>Enabled</StatusBadge>)

    expect(screen.getByText("Enabled")).toHaveAttribute(
      "data-variant",
      "default",
    )
  })

  it("uses the outline variant for an inactive state", () => {
    render(<StatusBadge tone={activeStatusTone(false)}>Disabled</StatusBadge>)

    expect(screen.getByText("Disabled")).toHaveAttribute(
      "data-variant",
      "outline",
    )
  })
})
