import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { ReactElement } from "react"
import { describe, expect, it, vi } from "vitest"
import { ExtensionSettingsForm } from "@/components/admin/platform/extension-settings-form"
import { LanguageProvider } from "@/lib/i18n"
import { installPanel, problem } from "@/test/panel"

function renderForm(ui: ReactElement) {
  installPanel().on("GET /api/v1/users/me", () => problem(401, "no session"))
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })

  return render(
    <QueryClientProvider client={queryClient}>
      <LanguageProvider>{ui}</LanguageProvider>
    </QueryClientProvider>,
  )
}
describe("extension settings form", () => {
  it("renders declared fields with defaults and saves edited values", async () => {
    const onSave = vi.fn()
    const user = userEvent.setup()
    renderForm(
      <ExtensionSettingsForm
        extensionName="greeter"
        fields={[
          {
            key: "greeting",
            label: "Greeting",
            default: "hello",
            value: "hi",
          },
          { key: "note", label: "Note", default: null, value: "" },
        ]}
        onSave={onSave}
      />,
    )

    expect(screen.getByLabelText("Greeting")).toHaveValue("hi")
    expect(screen.getByText("Default: hello")).toBeInTheDocument()

    await user.clear(screen.getByLabelText("Greeting"))
    await user.type(screen.getByLabelText("Greeting"), "welcome")
    await user.type(screen.getByLabelText("Note"), "ready")
    await user.click(screen.getByRole("button", { name: "Save settings" }))

    expect(onSave).toHaveBeenCalledWith({
      greeting: "welcome",
      note: "ready",
    })
  })

  it("disables the form while saving and reports the error", () => {
    renderForm(
      <ExtensionSettingsForm
        extensionName="greeter"
        fields={[
          { key: "greeting", label: "Greeting", default: null, value: "hi" },
        ]}
        saving
        error="Could not save settings"
        onSave={() => {}}
      />,
    )

    expect(screen.getByLabelText("Greeting")).toBeDisabled()
    expect(screen.getByRole("button", { name: "Saving..." })).toBeDisabled()
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not save settings",
    )
  })

  it("shows an empty state when the extension declares no settings", () => {
    renderForm(
      <ExtensionSettingsForm
        extensionName="plain"
        fields={[]}
        onSave={() => {}}
      />,
    )

    expect(screen.getByText("No settings")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Save settings" }),
    ).not.toBeInTheDocument()
  })
})
