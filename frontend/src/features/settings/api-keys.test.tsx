import { screen } from "@testing-library/react"
import { beforeEach, describe, expect, it } from "vitest"
import type { OrganizationView, PublicBrandingView, UserView } from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The personal and organization API key placeholders.
let panel: Panel

const owner = {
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

function mockAccountReads() {
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([organization])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: organization.id }),
  )
  panel.on("GET /api/v1/users/me", () => json(owner))
}

beforeEach(() => {
  panel = installPanel()
})

describe("the API keys placeholder", () => {
  it("shows an inert personal API keys section without API requests or controls", async () => {
    mockAccountReads()
    panel.on("GET /api/v1/passkeys", () => json(page([])))
    panel.on("GET /api/v1/sso/identities", () => json(page([])))
    panel.on("GET /api/v1/sessions", () => json(page([])))

    renderApp("/settings/security")

    expect(
      await screen.findByRole("heading", { name: "API keys" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Create API key" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /revoke/i }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) =>
        new URL(call.url).pathname.startsWith("/api/v1/api-keys"),
      ),
    ).toBe(false)
  })

  it("shows an inert organization API keys section without API requests or controls", async () => {
    mockAccountReads()

    renderApp("/organization/acme/settings")

    expect(
      await screen.findByRole("heading", { name: "API keys" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Create API key" }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) => {
        const path = new URL(call.url).pathname
        return (
          path === "/api/v1/api-keys" ||
          path === `/api/v1/organizations/${organization.id}/api-keys`
        )
      }),
    ).toBe(false)
  })
})
