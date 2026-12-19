import { screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { OrganizationView, PublicBrandingView, UserView } from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The organization invitations form uses the standard shadcn/ui select.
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
  panel.on("GET /api/v1/organizations", () => json(page([organization])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: organization.id }),
  )
})

describe("the organization invitations form", () => {
  it("invites an address with the role chosen from the standard select", async () => {
    panel.on(`GET /api/v1/organizations/${organization.id}/members`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/invitations`, () =>
      json(page([])),
    )
    panel.on(`POST /api/v1/organizations/${organization.id}/invitations`, () =>
      json(
        {
          id: "6a1c1f1e-0000-4000-8000-0000000000d2",
          email: "invitee@example.com",
          role: "admin",
          expires_at: "2026-12-22T10:00:00Z",
        },
        201,
      ),
    )

    renderApp("/organization/acme/people")

    const role = await screen.findByLabelText("Role")
    expect(role).toHaveAttribute("role", "combobox")

    await userEvent.click(role)
    await userEvent.click(await screen.findByRole("option", { name: "admin" }))
    await userEvent.type(screen.getByLabelText("Email"), "invitee@example.com")
    await userEvent.click(screen.getByRole("button", { name: "Invite" }))

    const call = panel.calls.find(
      (request) =>
        request.method === "POST" &&
        request.url.endsWith(
          `/api/v1/organizations/${organization.id}/invitations`,
        ),
    )
    expect(call).toBeDefined()
    expect(await call?.json()).toEqual({
      email: "invitee@example.com",
      role: "admin",
    })
  })
})
