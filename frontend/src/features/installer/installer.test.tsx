import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { InstallerStatusView, PublicBrandingView } from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// Full-app tests load the generated route tree on a cold transform cache.
const SLOW = { timeout: 60_000 }

let panel: Panel

const branding = {
  site_name: "Leaf",
  primary_color: "#0f172a",
  accent_color: "#2563eb",
  default_theme: "system",
  default_language: "en-US",
  display_width: "normal",
  navigation_layout: "side",
  light_enabled: true,
  dark_enabled: true,
  attribution: { text: "Leaf", url: "https://example.com", visible: true },
} satisfies PublicBrandingView

const status = {
  steps: [
    { id: "requirements", title: "Requirements" },
    { id: "environment", title: "Environment" },
    { id: "database", title: "Database" },
  ],
  languages: ["en-US", "pt-BR"],
  requirements: {
    passed: true,
    missing: [],
    requirements: [
      { key: "runtime", label: "Runtime version", passed: true, detail: null },
    ],
  },
} satisfies InstallerStatusView

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/users/me", () =>
    problem(401, "Authentication required"),
  )
})

describe("the installer screen", () => {
  it(
    "walks from requirements to environment and validates the step",
    {
      timeout: 60_000,
    },
    async () => {
      let environmentBody: unknown
      panel.on("GET /api/v1/installer", () => json(status))
      panel.on("GET /api/v1/installer/eggs", () => json({ categories: [] }))
      panel.on("POST /api/v1/installer/steps/requirements", () =>
        json({ next: "environment" }),
      )
      panel.on("POST /api/v1/installer/steps/environment", async (request) => {
        environmentBody = await request.json()
        return json({ next: "database" })
      })

      renderApp("/installer")

      expect(
        await screen.findByRole("heading", { name: "Requirements" }, SLOW),
      ).toBeInTheDocument()
      expect(screen.getByText("Runtime version")).toBeInTheDocument()
      await userEvent.click(screen.getByRole("button", { name: "Continue" }))

      expect(
        await screen.findByRole("heading", { name: "Environment" }),
      ).toBeInTheDocument()
      await userEvent.click(screen.getByRole("button", { name: "Continue" }))

      await waitFor(() => {
        expect(environmentBody).toMatchObject({
          panel_name: "Leaf",
          environment: "production",
          language: "en-US",
        })
      })
      expect(
        await screen.findByRole("heading", { name: "Database" }),
      ).toBeInTheDocument()
    },
  )
})
