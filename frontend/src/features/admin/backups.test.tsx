import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { UserView } from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The admin backups screen: destination credentials are submitted.
let panel: Panel
const SLOW = { timeout: 60_000 }

const rootAdmin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
} satisfies UserView

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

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
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/users/me", () => json(rootAdmin))
  panel.on("GET /api/v1/backups/servers", () => json(page([])))
  panel.on("GET /api/v1/backups/plans", () => json(page([])))
  panel.on("GET /api/v1/backups/history", () => json(page([])))
  panel.on("GET /api/v1/backups/panel", () => json(page([])))
  panel.on("GET /api/v1/backup-hosts/schemas", () => json(page([])))
  panel.on("GET /api/v1/backup-hosts", () => json(page([])))
  panel.on("GET /api/v1/backups/settings", () =>
    json({
      prune_age_seconds: 0,
      random_host_selection: false,
      throttle: null,
    }),
  )
  panel.on("GET /api/v1/backups/orphaned", () => json(page([])))
})

describe("the admin backups screen", () => {
  it("submits destination credentials", SLOW, async () => {
    let created: unknown
    panel.on("POST /api/v1/backups/servers", async (request) => {
      created = await request.json()
      return json(
        {
          id: "6a1c1f1e-0000-4000-8000-0000000000b1",
          name: "offsite",
          kind: "s3",
          bucket: "leaf-backups",
          directory: "prod",
          has_credentials: true,
          nodes: [],
          endpoint: null,
        },
        201,
      )
    })

    renderApp("/admin/backups")

    expect(
      await screen.findByRole("heading", { name: "Backups" }, SLOW),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("button", { name: "Add destination" }),
    )
    const dialog = await screen.findByRole("dialog")
    await userEvent.type(within(dialog).getByLabelText("Name"), "offsite")
    await userEvent.type(within(dialog).getByLabelText("Directory"), "prod")
    await userEvent.type(
      within(dialog).getByLabelText("Credentials"),
      "s3-secret",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add destination" }),
    )

    await waitFor(() => {
      expect(created).toMatchObject({
        name: "offsite",
        kind: "local",
        directory: "prod",
        credentials: "s3-secret",
      })
    }, SLOW)
  })
})
