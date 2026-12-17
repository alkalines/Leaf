import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  BrandingView,
  InvitationView,
  LinkedIdentityView,
  MemberView,
  NodeView,
  OrganizationView,
  PageOfApiKeyView,
  PageOfDeviceSessionView,
  PasskeyView,
  PermissionCatalogView,
  ProviderView,
  PublicBrandingView,
  RoleView,
  ServerView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The admin screens behind the admin guard, and the security settings screen.
let panel: Panel

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
} satisfies UserView

const plain = {
  ...admin,
  id: "6a1c1f1e-0000-4000-8000-000000000002",
  email: "user@example.com",
  is_admin: false,
  roles: [],
  permissions: [],
} satisfies UserView

const node = {
  id: "6a1c1f1e-0000-4000-8000-00000000000a",
  name: "agent",
  hostname: "127.0.0.1",
  port: 7171,
  location: "e2e",
  status: "online",
  last_seen: "2026-12-15T10:00:00Z",
  kinds: [],
  memory_total_mb: 0,
  disk_total_gb: 0,
} satisfies NodeView

const branding = {
  site_name: "Alkalines Leaf",
  primary_color: "#0f172a",
  accent_color: "#2563eb",
  default_theme: "system",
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

/// The reads every authenticated layout makes for branding and organizations.
function mockLayoutReads() {
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
}

/// The reads the security settings cards make on mount.
function mockSecurityReads() {
  panel.on("GET /api/v1/passkeys", () => json([] satisfies PasskeyView[]))
  panel.on("GET /api/v1/api-keys", () =>
    json(page([]) satisfies PageOfApiKeyView),
  )
  panel.on("GET /api/v1/sso/identities", () =>
    json([] satisfies LinkedIdentityView[]),
  )
  panel.on("GET /api/v1/sessions", () =>
    json(page([]) satisfies PageOfDeviceSessionView),
  )
}

beforeEach(() => {
  panel = installPanel()
  mockLayoutReads()
})

describe("the admin node screen", () => {
  it("lists each node with its status and last-seen time", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    expect(await screen.findByText("agent")).toBeInTheDocument()
    expect(screen.getByText("online")).toBeInTheDocument()
    // The last-seen column reads as an age, not as the raw timestamp.
    expect(screen.getByText(/ago|never/)).toBeInTheDocument()
  })

  it("keeps a non-admin out", async () => {
    panel.on("GET /api/v1/users/me", () => json(plain))
    panel.on("GET /api/v1/servers", () => json(page([])))

    renderApp("/admin/nodes")

    // The guard sends them to the dashboard, which never asks for nodes.
    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Dashboard" }),
      ).toBeInTheDocument()
    })
    expect(panel.calls.some((call) => call.url.includes("/api/v1/nodes"))).toBe(
      false,
    )
  })
})

describe("the admin navigation", () => {
  it("lists the administration sections in the main sidebar", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const nav = await screen.findByRole("navigation", { name: "Main" })

    expect(
      await within(nav).findByRole("link", { name: "Overview" }),
    ).toHaveAttribute("href", "/admin")
    for (const [label, href] of [
      ["Nodes", "/admin/nodes"],
      ["Users", "/admin/users"],
      ["Access Control", "/admin/access"],
      ["Organizations", "/admin/organizations"],
      ["Servers", "/admin/servers"],
      ["General Settings", "/admin/settings"],
    ]) {
      expect(
        within(nav)
          .getAllByRole("link", { name: label })
          .some((link) => link.getAttribute("href") === href),
      ).toBe(true)
    }
    expect(
      screen.queryByRole("navigation", { name: "Administration" }),
    ).not.toBeInTheDocument()
  })

  it("shows only the administration sections the caller may use", async () => {
    const limited = {
      ...plain,
      permissions: ["node list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(limited))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const nav = await screen.findByRole("navigation", { name: "Main" })

    expect(
      await within(nav).findByRole("link", { name: "Nodes" }),
    ).toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Users" }),
    ).not.toBeInTheDocument()
  })
})

describe("the admin user screen", () => {
  it("keeps a non-admin out", async () => {
    panel.on("GET /api/v1/users/me", () => json(plain))
    panel.on("GET /api/v1/servers", () => json(page([])))

    renderApp("/admin/users")

    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Dashboard" }),
      ).toBeInTheDocument()
    })
    expect(panel.calls.some((call) => call.url.endsWith("/api/v1/users"))).toBe(
      false,
    )
  })

  it("lists the accounts for an administrator", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))
    panel.on("GET /api/v1/roles", () => json(page([])))

    renderApp("/admin/users")

    // The sidebar already shows the signed-in account, so the second email is
    // what proves the table itself rendered.
    expect(await screen.findByText("user@example.com")).toBeInTheDocument()
    expect(screen.getAllByText("admin@example.com").length).toBeGreaterThan(1)
  })

  it("edits a user profile and roles from the row actions menu", async () => {
    const role = {
      id: "6a1c1f1e-0000-4000-8000-0000000000c1",
      name: "Operators",
      permissions: ["node list"],
      node_ids: null,
      built_in: false,
    } satisfies RoleView

    let updateBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))
    panel.on("GET /api/v1/roles", () => json(page([role])))
    panel.on(`PATCH /api/v1/users/${plain.id}`, async (request) => {
      updateBody = (await request.json()) as Record<string, unknown>

      return json({ ...plain, ...updateBody })
    })
    panel.on(`POST /api/v1/users/${plain.id}/roles`, () => json({}))

    renderApp("/admin/users")

    await screen.findByText("user@example.com")
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for user@example.com" }),
    )

    expect(
      screen.getByRole("menuitem", { name: "Reset password" }),
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }))

    const dialog = await screen.findByRole("dialog")
    const email = within(dialog).getByLabelText("Email")
    await userEvent.clear(email)
    await userEvent.type(email, "renamed@example.com")
    await userEvent.click(
      within(dialog).getByRole("switch", { name: "Administrator" }),
    )

    await userEvent.click(within(dialog).getByLabelText("Add role"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Operators" }),
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Assign" }),
    )

    expect(
      panel.calls.some(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith(`/api/v1/users/${plain.id}/roles`),
      ),
    ).toBe(true)

    await userEvent.click(within(dialog).getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(updateBody).toBeDefined()
    })
    expect(updateBody).toMatchObject({
      email: "renamed@example.com",
      is_admin: true,
      externally_managed: false,
    })
  })

  it("deletes a user from the row actions menu after confirmation", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))
    panel.on("GET /api/v1/roles", () => json(page([])))
    panel.on(
      `DELETE /api/v1/users/${plain.id}`,
      () => new Response(null, { status: 204 }),
    )

    renderApp("/admin/users")

    await screen.findByText("user@example.com")
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for user@example.com" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))

    const confirm = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(confirm).getByRole("button", { name: "Delete" }),
    )

    expect(
      panel.calls.some(
        (call) =>
          call.method === "DELETE" &&
          call.url.endsWith(`/api/v1/users/${plain.id}`),
      ),
    ).toBe(true)
  })
})

describe("the admin access control screen", () => {
  it("lists roles and the permission catalog", async () => {
    const role = {
      id: "6a1c1f1e-0000-4000-8000-0000000000c1",
      name: "Operators",
      permissions: ["node list", "node view"],
      node_ids: null,
      built_in: false,
    } satisfies RoleView
    const catalog = {
      groups: [{ resource: "node", permissions: ["node list", "node view"] }],
    } satisfies PermissionCatalogView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/permissions", () => json(catalog))
    panel.on("GET /api/v1/roles", () => json(page([role])))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))

    renderApp("/admin/access")

    expect(
      await screen.findByRole("heading", { name: "Access Control" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("Operators")).toBeInTheDocument()
    expect(screen.getAllByText("node list").length).toBeGreaterThan(0)
    expect(screen.getByText("2 granted")).toBeInTheDocument()
  })
})

describe("the admin organizations screen", () => {
  it("lists organizations and inspects members and invitations", async () => {
    const organization = {
      id: "6a1c1f1e-0000-4000-8000-0000000000d1",
      name: "Acme",
      slug: "acme",
    } satisfies OrganizationView
    const member = {
      user_id: plain.id,
      role: "member",
      joined_at: "2026-12-15T10:00:00Z",
    } satisfies MemberView
    const invitation = {
      id: "6a1c1f1e-0000-4000-8000-0000000000d2",
      email: "invitee@example.com",
      role: "member",
      expires_at: "2026-12-22T10:00:00Z",
    } satisfies InvitationView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/admin/organizations", () =>
      json(page([organization])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/members`, () =>
      json(page([member])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/invitations`, () =>
      json(page([invitation])),
    )
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))

    renderApp("/admin/organizations")

    expect(
      await screen.findByRole("heading", { name: "Organizations" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("Acme")).toBeInTheDocument()
    expect(screen.getByText("acme")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Inspect" }))

    expect(await screen.findByText(plain.id)).toBeInTheDocument()
    expect(await screen.findByText("invitee@example.com")).toBeInTheDocument()
  })
})

describe("the admin servers screen", () => {
  it("lists every server with its owner and state", async () => {
    const server = {
      id: "6a1c1f1e-0000-4000-8000-0000000000e1",
      name: "alpha",
      kind: "container",
      cores: 2,
      memory_mb: 1024,
      disk_gb: 10,
      image: "images:alpine/3.22",
      node_id: node.id,
      owner_id: admin.id,
      owner_type: "user",
      organization_id: null,
      status: "running",
      advanced: {
        boot_order: [],
        cpu_mode: "host-passthrough",
        cpu_pinning: [],
        disk_cache: "none",
        io_mode: "threads",
        mac_anti_spoofing: false,
        memory_overcommit_percent: 100,
        numa: false,
      },
      bandwidth_limit_gb: 0,
      bandwidth_suspended: false,
      bandwidth_used_bytes: 0,
      locked: false,
      notes: "",
      reinstall_count: 0,
      reinstall_limit: 0,
      rescue_enabled: false,
      speed_cap_download_mbps: 0,
      speed_cap_interface_mbps: 0,
      speed_cap_upload_mbps: 0,
      suspended: false,
      tags: [],
      vnc_keymap: "en-us",
    } satisfies ServerView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/admin/servers", () => json(page([server])))

    renderApp("/admin/servers")

    expect(
      await screen.findByRole("heading", { name: "Servers" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("alpha")).toBeInTheDocument()
    expect(screen.getByText("running")).toBeInTheDocument()
  })
})

describe("the admin general settings screen", () => {
  it("renders the persisted branding and authentication providers", async () => {
    const settings = {
      site_name: "Leaf",
      logo: null,
      favicon: null,
      primary_color: "#0f172a",
      accent_color: "#2563eb",
      default_theme: "system",
      light_enabled: true,
      dark_enabled: true,
      forced_theme: null,
      attribution_visible: true,
      avatar_provider: "initials",
    } satisfies BrandingView
    const provider = {
      id: "6a1c1f1e-0000-4000-8000-0000000000f1",
      provider_id: "github",
      kind: "social",
      issuer: null,
      client_id: "client",
      callback_url: "https://panel.example.com/callback",
      scopes: ["read:user"],
      enabled: true,
      organization_id: null,
    } satisfies ProviderView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings/branding", () => json(settings))
    panel.on("GET /api/v1/sso/providers", () => json(page([provider])))

    renderApp("/admin/settings")

    expect(
      await screen.findByRole("heading", { name: "General Settings" }),
    ).toBeInTheDocument()
    expect(await screen.findByLabelText("Site name")).toHaveValue("Leaf")
    expect(await screen.findByText("github")).toBeInTheDocument()
  })

  it("edits branding colors with the color picker and saves them", async () => {
    const settings = {
      site_name: "Leaf",
      logo: null,
      favicon: null,
      primary_color: "#0f172a",
      accent_color: "#2563eb",
      default_theme: "system",
      light_enabled: true,
      dark_enabled: true,
      forced_theme: null,
      attribution_visible: true,
      avatar_provider: "initials",
    } satisfies BrandingView

    let updateBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings/branding", () => json(settings))
    panel.on("GET /api/v1/sso/providers", () => json(page([])))
    panel.on("PATCH /api/v1/settings/branding", async (request) => {
      updateBody = (await request.json()) as Record<string, unknown>

      return json({ ...settings, ...updateBody })
    })

    renderApp("/admin/settings")

    const primary = await screen.findByLabelText("Primary color")
    expect(primary).toHaveValue("#0F172A")
    await userEvent.click(
      screen.getByRole("button", { name: "Choose primary color" }),
    )
    expect(await screen.findByRole("dialog")).toBeInTheDocument()
    // The saturation/lightness area paints through its background part, and
    // branding hex colors have no opacity slider.
    expect(
      document.querySelector('[data-slot="color-picker-area-background"]'),
    ).toBeInTheDocument()
    expect(screen.getAllByRole("slider")).toHaveLength(2)
    await userEvent.keyboard("{Escape}")

    await userEvent.clear(primary)
    await userEvent.type(primary, "#ff0000{Enter}")
    await userEvent.click(
      screen.getByRole("button", { name: "Save general settings" }),
    )

    await waitFor(() => {
      expect(updateBody).toBeDefined()
    })
    expect(updateBody).toMatchObject({
      primary_color: "#ff0000",
    })
  })
})

describe("the security settings screen", () => {
  it("changes the password and reports it", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockSecurityReads()
    panel.on(
      "PUT /api/v1/users/me/password",
      () => new Response(null, { status: 204 }),
    )

    renderApp("/settings/security")

    await userEvent.type(
      await screen.findByLabelText("Current password"),
      "old password",
    )
    await userEvent.type(screen.getByLabelText("New password"), "new password")
    await userEvent.type(
      screen.getByLabelText("Confirm password"),
      "new password",
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Change password" }),
    )

    expect(await screen.findByText("Password changed.")).toBeInTheDocument()
  })

  it("shows the 2FA secret and confirms the activation", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockSecurityReads()
    panel.on("POST /api/v1/users/me/two-factor", () =>
      json({
        secret: "JBSWY3DPEHPK3PXP",
        otpauth_uri:
          "otpauth://totp/Leaf:admin@example.com?secret=JBSWY3DPEHPK3PXP",
      }),
    )
    panel.on("POST /api/v1/users/me/two-factor/verifications", () =>
      json({ recovery_codes: ["ABCD-1234"] }),
    )

    renderApp("/settings/security")

    await userEvent.click(
      await screen.findByRole("button", { name: "Enable two-factor" }),
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Start activation" }),
    )

    expect(await screen.findByLabelText("Setup key")).toHaveValue(
      "JBSWY3DPEHPK3PXP",
    )

    await userEvent.type(screen.getByLabelText("Code from the app"), "123456")
    await userEvent.click(
      screen.getByRole("button", { name: "Confirm activation" }),
    )

    expect(await screen.findByText("ABCD-1234")).toBeInTheDocument()
    expect(
      panel.calls.some((call) =>
        call.url.endsWith("/api/v1/users/me/two-factor/verifications"),
      ),
    ).toBe(true)
  })

  it("shows the API error when the current password is wrong", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockSecurityReads()
    panel.on("PUT /api/v1/users/me/password", () =>
      problem(422, "the current password is wrong"),
    )

    renderApp("/settings/security")

    await userEvent.type(
      await screen.findByLabelText("Current password"),
      "wrong",
    )
    await userEvent.type(screen.getByLabelText("New password"), "new password")
    await userEvent.type(
      screen.getByLabelText("Confirm password"),
      "new password",
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Change password" }),
    )

    expect(
      await screen.findByText("the current password is wrong"),
    ).toBeInTheDocument()
  })
})
