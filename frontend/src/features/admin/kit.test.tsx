import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { Field } from "@/features/admin/kit"

describe("Field", () => {
  it("binds the label to its text input and forwards changes", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()

    render(<Field id="name" label="Name" value="" onChange={onChange} />)

    await user.type(screen.getByLabelText("Name"), "a")

    expect(onChange).toHaveBeenCalledWith("a")
  })

  it("wraps a custom control under the same label", () => {
    render(
      <Field id="pool" label="Pool">
        {/* oxlint-disable-next-line jsx-a11y/control-has-associated-label -- Field binds the label through htmlFor. */}
        <select id="pool" />
      </Field>,
    )

    expect(screen.getByLabelText("Pool")).toBe(screen.getByRole("combobox"))
  })
})
