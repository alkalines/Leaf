import { screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { OrganizationView, PublicBrandingView, UserView } from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The organization switcher lives at the bottom of the sidebar, with Personal
/// always available before the organizations the account belongs to.
let panel: Panel

const account = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "owner@example.com",
  display_name: "Owner",
  is_admin: false,
  two_factor_active: false,
  email_verified: true,
  externally_managed: false,
  roles: [],
  permissions: [],
} satisfies UserView

const organization = {
  id: "6a1c1f1e-0000-4000-8000-0000000000d1",
  name: "Acme",
  slug: "acme",
  logo: null,
} satisfies OrganizationView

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

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/users/me", () => json(account))
  panel.on("GET /api/v1/servers", () => json(page([])))
})

describe("the user menu organization switcher", () => {
  it("lists Personal before the organizations and clears the active organization", async () => {
    let active: string | null = organization.id

    panel.on("GET /api/v1/organizations", () => json(page([organization])))
    panel.on("GET /api/v1/organizations/active", () =>
      json({ organization_id: active }),
    )
    panel.on("DELETE /api/v1/organizations/active", () => {
      active = null

      return new Response(null, { status: 204 })
    })

    renderApp("/")

    await userEvent.click(
      await screen.findByRole("button", { name: "Switch organization" }),
    )

    const options = await screen.findAllByRole("menuitemradio")
    expect(options.map((option) => option.textContent)).toEqual([
      expect.stringContaining("Personal"),
      expect.stringContaining("Acme"),
    ])
    expect(
      screen.getByRole("menuitem", { name: /Create organization/ }),
    ).toBeInTheDocument()

    await userEvent.click(options[0])

    expect(
      panel.calls.some(
        (call) =>
          call.method === "DELETE" &&
          call.url.endsWith("/api/v1/organizations/active"),
      ),
    ).toBe(true)
  })

  it("keeps Personal available when the account belongs to no organization", async () => {
    panel.on("GET /api/v1/organizations", () => json(page([])))
    panel.on("GET /api/v1/organizations/active", () =>
      json({ organization_id: null }),
    )

    renderApp("/")

    await userEvent.click(
      await screen.findByRole("button", { name: "Switch organization" }),
    )

    expect(
      await screen.findByRole("menuitemradio", { name: /Personal/ }),
    ).toBeInTheDocument()
  })
})
