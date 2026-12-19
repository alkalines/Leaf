import { screen } from "@testing-library/react"
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import type {
  ExtensionPointsView,
  PublicBrandingView,
  UserView,
} from "@/client"
import { resetRenderHooks } from "@/lib/render-hooks"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// Extension points served by the API: render hook content and administrative
/// screens.
let panel: Panel

const SLOW = { timeout: 60_000 }

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  display_name: "Admin",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
} satisfies UserView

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
  attribution: {
    text: "Powered by Alkalines Leaf",
    url: "https://example.com",
    visible: true,
  },
} satisfies PublicBrandingView

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

function points(overrides: Partial<ExtensionPointsView> = {}) {
  return {
    admin_screens: [],
    language_packs: [],
    render_hooks: [],
    ...overrides,
  } satisfies ExtensionPointsView
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/servers", () => json(page([])))
  panel.on("GET /api/v1/notices", () => json(page([])))
  panel.on("GET /api/v1/users/me", () => json(admin))
})

afterEach(() => {
  resetRenderHooks()
})

describe("extension points", () => {
  it("renders render hook content contributed by an extension at its position", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/extensions/points", () =>
      json(
        points({
          render_hooks: [
            { position: "footer_start", content: "<p>Extension footer</p>" },
            { position: "header_actions", content: "<p>Extension action</p>" },
          ],
        }),
      ),
    )

    renderApp("/")

    await screen.findByRole("button", { name: "Account menu" }, SLOW)
    const [banner] = screen.getAllByRole("banner")
    expect(
      await screen.findByText("Extension action", {}, SLOW),
    ).toBeInTheDocument()
    expect(banner).toHaveTextContent("Extension action")
    expect(
      await screen.findByText("Extension footer", {}, SLOW),
    ).toBeInTheDocument()
  })

  it("renders an extension administrative screen in the admin area", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/extensions/points", () =>
      json(
        points({
          admin_screens: [
            {
              id: "audit",
              title: "Audit",
              route: "/extensions/audit",
              asset_bundle: null,
              required_permission: null,
            },
          ],
        }),
      ),
    )

    renderApp("/extensions/audit")

    expect(
      await screen.findByRole("navigation", { name: "Administration" }, SLOW),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole("heading", { name: "Audit" }, SLOW),
    ).toBeInTheDocument()
  })

  it("refuses an extension administrative screen without its permission", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/users/me", () =>
      json({
        ...admin,
        id: "6a1c1f1e-0000-4000-8000-000000000002",
        email: "member@example.com",
        is_admin: false,
        roles: [],
        permissions: [],
      } satisfies UserView),
    )
    panel.on("GET /api/v1/extensions/points", () =>
      json(
        points({
          admin_screens: [
            {
              id: "audit",
              title: "Audit",
              route: "/extensions/audit",
              asset_bundle: null,
              required_permission: "audit view",
            },
          ],
        }),
      ),
    )

    renderApp("/extensions/audit")

    expect(await screen.findByRole("alert", {}, SLOW)).toHaveTextContent(
      /permission/i,
    )
    expect(
      screen.queryByRole("heading", { name: "Audit" }),
    ).not.toBeInTheDocument()
  })
})
