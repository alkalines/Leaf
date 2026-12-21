import { render, screen } from "@testing-library/react"
import { Bell } from "lucide-react"
import { describe, expect, it } from "vitest"
import {
  ErrorAlert,
  ErrorText,
  LoadingText,
  SettingsCard,
  SettingsGroup,
  StatCard,
} from "@/components/interface/primitives"
import { ApiError } from "@/lib/api"

describe("shared interface feedback", () => {
  it("renders a StatCard icon inline beside the label without a tile", () => {
    const { container } = render(
      <StatCard label="Notifications" value={3} icon={Bell} tone="info" />,
    )

    const card = container.querySelector('[data-slot="stat-card"]')
    const label = screen.getByText("Notifications")
    expect(card?.querySelector(".bg-muted")).toBeNull()
    expect(label.parentElement?.querySelector("svg")).not.toBeNull()
    expect(screen.getByText("3")).toHaveClass("text-info")
  })

  it("renders ErrorText as an alert paragraph", () => {
    render(<ErrorText>Request failed</ErrorText>)

    expect(screen.getByRole("alert")).toHaveTextContent("Request failed")
  })

  it("renders ErrorAlert from an error value", () => {
    render(<ErrorAlert error={new ApiError(400, { detail: "Boom" })} />)

    expect(screen.getByRole("alert")).toHaveTextContent("Boom")
  })

  it("renders LoadingText as muted text", () => {
    render(<LoadingText />)

    expect(screen.getByText("Loading")).toHaveClass("text-muted-foreground")
  })

  it("renders a SettingsCard heading, body, and footer", () => {
    render(
      <SettingsCard
        title="Profile"
        footer={<button type="button">Save</button>}
      >
        <p>Body</p>
      </SettingsCard>,
    )

    expect(screen.getByRole("heading", { name: "Profile" })).toBeInTheDocument()
    expect(screen.getByText("Body")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Save" })).toBeInTheDocument()
  })

  it("renders a SettingsGroup error inside its surface", () => {
    render(
      <SettingsGroup
        title="Group"
        error={new ApiError(400, { detail: "Boom" })}
      >
        <p>Row</p>
      </SettingsGroup>,
    )

    expect(screen.getByRole("alert")).toHaveTextContent("Boom")
    expect(screen.getByText("Row")).toBeInTheDocument()
  })
})
