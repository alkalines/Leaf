import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { LanguageProvider } from "@/lib/i18n"
import { installPanel, json, type Panel } from "@/test/panel"
import { Appearance } from "./appearance"

let panel: Panel

const account = (customization?: unknown) => ({
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "owner@example.com",
  is_admin: false,
  two_factor_active: false,
  customization,
})

function renderAppearance() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })

  return render(
    <QueryClientProvider client={queryClient}>
      <LanguageProvider>
        <Appearance />
      </LanguageProvider>
    </QueryClientProvider>,
  )
}

beforeEach(() => {
  panel = installPanel()
})

describe("appearance console preferences", () => {
  it("loads and saves console rows and font size in the profile customization", async () => {
    let savedBody: unknown
    panel.on("GET /api/v1/users/me", () =>
      json(
        account({
          density: "compact",
          console_rows: 40,
          console_font_size: 16,
        }),
      ),
    )
    panel.on("PATCH /api/v1/users/me", async (request) => {
      savedBody = await request.json()
      const customization =
        typeof savedBody === "object" &&
        savedBody !== null &&
        "customization" in savedBody
          ? savedBody.customization
          : undefined

      return json(account(customization))
    })

    renderAppearance()

    const rows = await screen.findByLabelText("Console rows")
    await waitFor(() => {
      expect(rows).toHaveValue(40)
    })
    const fontSize = screen.getByLabelText("Console font size")
    expect(fontSize).toHaveValue(16)

    await userEvent.clear(rows)
    await userEvent.type(rows, "50")
    await userEvent.clear(fontSize)
    await userEvent.type(fontSize, "18")
    await userEvent.click(
      screen.getByRole("button", { name: "Save console preferences" }),
    )

    await waitFor(() => {
      expect(savedBody).toBeDefined()
    })
    expect(savedBody).toMatchObject({
      customization: {
        density: "compact",
        console_rows: 50,
        console_font_size: 18,
      },
    })
  })
})
