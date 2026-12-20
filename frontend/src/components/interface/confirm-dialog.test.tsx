import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"

describe("ConfirmDialog", () => {
  it("shows the title and description and confirms the action", async () => {
    const user = userEvent.setup()
    const onConfirm = vi.fn()

    render(
      <ConfirmDialog
        open
        onOpenChange={() => {}}
        title="Delete item"
        description="Delete this item?"
        confirmLabel="Delete"
        onConfirm={onConfirm}
      />,
    )

    expect(screen.getByRole("alertdialog")).toBeInTheDocument()
    expect(screen.getByText("Delete item")).toBeInTheDocument()
    expect(screen.getByText("Delete this item?")).toBeInTheDocument()

    await user.click(screen.getByRole("button", { name: "Delete" }))

    expect(onConfirm).toHaveBeenCalledOnce()
  })

  it("disables the confirm button while pending", () => {
    render(
      <ConfirmDialog
        open
        onOpenChange={() => {}}
        title="Delete item"
        description="Delete this item?"
        confirmLabel="Delete"
        pending
        onConfirm={() => {}}
      />,
    )

    expect(screen.getByRole("button", { name: "Delete" })).toBeDisabled()
  })

  it("closes through cancel", async () => {
    const user = userEvent.setup()
    const onOpenChange = vi.fn()

    render(
      <ConfirmDialog
        open
        onOpenChange={onOpenChange}
        title="Delete item"
        description="Delete this item?"
        confirmLabel="Delete"
        onConfirm={() => {}}
      />,
    )

    await user.click(screen.getByRole("button", { name: "Cancel" }))

    expect(onOpenChange).toHaveBeenCalledWith(false)
  })
})
