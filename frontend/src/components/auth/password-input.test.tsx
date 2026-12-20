import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it } from "vitest"
import { PasswordInput } from "@/components/auth/password-input"

describe("PasswordInput", () => {
  it("toggles the input between hidden and visible", async () => {
    const user = userEvent.setup()

    render(
      <div>
        <label htmlFor="password">Password</label>
        <PasswordInput
          id="password"
          name="password"
          value="secret"
          onChange={() => {}}
        />
      </div>,
    )

    const input = screen.getByLabelText("Password")
    expect(input).toHaveAttribute("type", "password")

    await user.click(screen.getByRole("button", { name: "Show password" }))
    expect(input).toHaveAttribute("type", "text")

    await user.click(screen.getByRole("button", { name: "Hide password" }))
    expect(input).toHaveAttribute("type", "password")
  })
})
