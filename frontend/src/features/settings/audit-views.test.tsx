import { screen, within } from "@testing-library/react"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  AuditEntryView,
  OrganizationView,
  PublicBrandingView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The organization audit view and the account activity view.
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

const member = {
  ...owner,
  id: "6a1c1f1e-0000-4000-8000-000000000002",
  email: "member@example.com",
  display_name: "Member",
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

const baseEntry = {
  id: "6a1c1f1e-0000-4000-8000-0000000000a1",
  event_id: "6a1c1f1e-0000-4000-8000-0000000000a2",
  sequence: 10,
  occurred_at: "2026-12-16T10:00:00Z",
  recorded_at: "2026-12-16T10:00:01Z",
  category: "organization",
  event: "organization.updated",
  outcome: "success",
  actor: {
    kind: "user",
    id: owner.id,
    label: "owner@example.com",
    role: "owner",
    auth_method: "session",
    token_id: null,
  },
  organization_id: organization.id,
  server_id: null,
  node_id: null,
  subjects: [{ kind: "organization", id: organization.id, label: "Acme" }],
  changes: [
    { field: "name", previous: "Acme", current: "Acme Labs", redacted: false },
  ],
  properties: {},
  ip: "203.0.113.7",
  user_agent: "Test Browser",
  correlation_id: "6a1c1f1e-0000-4000-8000-0000000000c1",
  intent_id: null,
  source: "panel",
  prev_hash: null,
  hash: "abc123",
} satisfies AuditEntryView

const ownerEntry = baseEntry

const memberEntry = {
  ...baseEntry,
  id: "6a1c1f1e-0000-4000-8000-0000000000a3",
  event_id: "6a1c1f1e-0000-4000-8000-0000000000a4",
  sequence: 11,
  event: "organization.member_added",
  actor: {
    kind: "user",
    id: member.id,
    label: "member@example.com",
    role: "member",
    auth_method: "session",
    token_id: null,
  },
  changes: [],
} satisfies AuditEntryView

const accountEntry = {
  ...baseEntry,
  id: "6a1c1f1e-0000-4000-8000-0000000000a5",
  event_id: "6a1c1f1e-0000-4000-8000-0000000000a6",
  sequence: 12,
  category: "server",
  event: "server.created",
  actor: {
    kind: "user",
    id: member.id,
    label: "member@example.com",
    role: null,
    auth_method: "session",
    token_id: null,
  },
  changes: [],
} satisfies AuditEntryView

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/users/me", () => json(owner))
  panel.on("GET /api/v1/organizations", () => json(page([organization])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: organization.id }),
  )
})

describe("the organization audit view", () => {
  it("shows the full log to an organization owner with a navigation link", async () => {
    panel.on(`GET /api/v1/organizations/${organization.id}/audit-logs`, () =>
      json({
        data: [ownerEntry, memberEntry],
        meta: { next_cursor: null },
      }),
    )

    renderApp("/organization/acme/audit")

    const nav = await screen.findByRole("navigation", {
      name: "Organization",
    })
    expect(
      within(nav).getByRole("link", { name: "Audit Log" }),
    ).toHaveAttribute("href", "/organization/acme/audit")
    expect(await screen.findByText("organization.updated")).toBeInTheDocument()
    expect(screen.getByText("organization.member_added")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /delete|prune|edit/i }),
    ).not.toBeInTheDocument()
  })

  it("shows only the member's own entries from the API", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))
    panel.on(`GET /api/v1/organizations/${organization.id}/audit-logs`, () =>
      json({
        data: [memberEntry],
        meta: { next_cursor: null },
      }),
    )

    renderApp("/organization/acme/audit")

    expect(
      await screen.findByText("organization.member_added"),
    ).toBeInTheDocument()
    expect(screen.queryByText("organization.updated")).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /delete|prune|edit/i }),
    ).not.toBeInTheDocument()
  })

  it("surfaces a not-found refusal from the organization audit endpoint", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))
    panel.on(`GET /api/v1/organizations/${organization.id}/audit-logs`, () =>
      problem(404, "organization not found"),
    )

    renderApp("/organization/acme/audit")

    expect(
      await screen.findByText("organization not found"),
    ).toBeInTheDocument()
    expect(screen.queryByText("organization.updated")).not.toBeInTheDocument()
    expect(
      screen.queryByText("organization.member_added"),
    ).not.toBeInTheDocument()
  })

  it("keeps a non-member out of the organization audit route", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))
    panel.on("GET /api/v1/organizations", () => json(page([])))
    panel.on("GET /api/v1/invitations", () => json(page([])))

    renderApp("/organization/acme/audit")

    expect(
      await screen.findByText("You do not belong to any organization yet."),
    ).toBeInTheDocument()
    expect(
      screen.getAllByRole("button", { name: "Create organization" }),
    ).toHaveLength(1)
    expect(panel.calls.some((call) => call.url.includes("/audit-logs"))).toBe(
      false,
    )
  })
})

describe("the account activity view", () => {
  it("shows the caller's own entries with a settings navigation link", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))
    panel.on("GET /api/v1/me/audit-logs", () =>
      json({ data: [accountEntry], meta: { next_cursor: null } }),
    )

    renderApp("/settings/activity")

    const nav = await screen.findByRole("navigation", { name: "Settings" })
    expect(within(nav).getByRole("link", { name: "Activity" })).toHaveAttribute(
      "href",
      "/settings/activity",
    )
    expect(await screen.findByText("server.created")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) => new URL(call.url).pathname === "/api/v1/me/audit-logs",
      ),
    ).toBe(true)
    expect(
      screen.queryByRole("button", { name: /delete|prune|edit/i }),
    ).not.toBeInTheDocument()
  })
})
