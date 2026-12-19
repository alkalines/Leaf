import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { useState } from "react"
import { describe, expect, it } from "vitest"
import {
  MultiValueInput,
  type MultiValueOption,
} from "@/components/interface/multi-value-input"

function Harness({
  initial = [],
  options,
  allowCustom = true,
}: {
  initial?: string[]
  options?: MultiValueOption[]
  allowCustom?: boolean
}) {
  const [value, setValue] = useState(initial)

  return (
    <div>
      <MultiValueInput
        id="values"
        label="Values"
        value={value}
        onChange={setValue}
        options={options}
        allowCustom={allowCustom}
      />
      <button type="button">Elsewhere</button>
    </div>
  )
}

describe("MultiValueInput", () => {
  it("renders chips and commits on Enter, comma, and blur", async () => {
    const user = userEvent.setup()
    render(<Harness />)

    const input = screen.getByLabelText("Values")
    await user.type(input, "alpha{Enter}")
    expect(screen.getByText("alpha")).toBeInTheDocument()
    expect(input).toHaveValue("")

    await user.type(input, "beta, gamma")
    expect(screen.getByText("beta")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Elsewhere" }))
    expect(screen.getByText("gamma")).toBeInTheDocument()
    expect(input).toHaveValue("")

    await user.click(screen.getByRole("button", { name: "Remove alpha" }))
    expect(screen.queryByText("alpha")).not.toBeInTheDocument()
  })

  it("splits pasted lists into unique chips", async () => {
    const user = userEvent.setup()
    render(<Harness />)

    const input = screen.getByLabelText("Values")
    await user.click(input)
    await user.paste("one, two\nthree, one")

    for (const value of ["one", "two", "three"]) {
      expect(screen.getByText(value)).toBeInTheDocument()
    }
    expect(screen.getAllByText("one")).toHaveLength(1)
  })

  it("removes the last chip with Backspace on an empty input", async () => {
    const user = userEvent.setup()
    render(<Harness initial={["alpha", "beta"]} />)

    const input = screen.getByLabelText("Values")
    await user.click(input)
    await user.keyboard("{Backspace}")

    expect(screen.getByText("alpha")).toBeInTheDocument()
    expect(screen.queryByText("beta")).not.toBeInTheDocument()
  })

  it("suggests options, hides selected ones, and rejects unknown values", async () => {
    const user = userEvent.setup()
    const options: MultiValueOption[] = [
      { value: "n1", label: "eu-1" },
      { value: "n2", label: "eu-2" },
      { value: "n3", label: "us-1" },
    ]
    render(<Harness options={options} allowCustom={false} />)

    const input = screen.getByLabelText("Values")
    await user.click(input)
    await user.click(screen.getByRole("option", { name: "eu-1" }))
    expect(screen.getByText("eu-1")).toBeInTheDocument()

    await user.click(input)
    expect(
      screen.queryByRole("option", { name: "eu-1" }),
    ).not.toBeInTheDocument()
    await user.type(input, "us")
    expect(
      screen.queryByRole("option", { name: "eu-2" }),
    ).not.toBeInTheDocument()
    await user.click(screen.getByRole("option", { name: "us-1" }))
    expect(screen.getByText("us-1")).toBeInTheDocument()

    await user.type(input, "unknown{Enter}")
    expect(screen.queryByText("unknown")).not.toBeInTheDocument()
  })

  it("expands grouped options into their member values", async () => {
    const user = userEvent.setup()
    const options: MultiValueOption[] = [
      { value: "n1", label: "eu-1" },
      { value: "n2", label: "eu-2" },
      {
        value: "region:Europe",
        label: "Europe (2 nodes)",
        values: ["n1", "n2"],
      },
    ]
    render(<Harness options={options} allowCustom={false} />)

    await user.click(screen.getByLabelText("Values"))
    await user.click(screen.getByRole("option", { name: "Europe (2 nodes)" }))

    const chips = screen.getByLabelText("Values").parentElement
    if (chips === null) {
      throw new Error("expected the chip field")
    }
    expect(within(chips).getByText("eu-1")).toBeInTheDocument()
    expect(within(chips).getByText("eu-2")).toBeInTheDocument()
    expect(
      screen.queryByRole("option", { name: "Europe (2 nodes)" }),
    ).not.toBeInTheDocument()
  })
})
