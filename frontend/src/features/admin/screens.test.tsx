import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  AuditEntryView,
  BrandingView,
  InvitationView,
  MemberView,
  NodeView,
  OrganizationView,
  PageOfApiKeyView,
  PageOfDeviceSessionView,
  PanelSettingsResponse,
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
  cpu_cores: 0,
  allocated_cpu_cores: 0,
  allocated_memory_mb: 0,
  allocated_disk_gb: 0,
  software_versions: {},
  cpu_overallocate_percent: 0,
  memory_overallocate_percent: 0,
  disk_overallocate_percent: 0,
  scheme: "https",
  behind_proxy: false,
  daemon_listen_port: 8080,
  daemon_connect_port: 8080,
  daemon_sftp_port: 2022,
  base_directory: "/var/lib/leaf",
  upload_size_bytes: 0,
  public: true,
  tags: [],
} satisfies NodeView

const branding = {
  site_name: "Alkalines Leaf",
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

/// The reads every authenticated layout makes for branding and organizations.
function mockLayoutReads() {
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
}

const runtimeSettings = {
  general: {
    display_units: "binary",
    display_width: "normal",
    navigation_layout: "side",
    default_language: "en-US",
    client_allocations_enabled: true,
    client_databases_enabled: true,
    client_databases_allow_random: true,
    allocation_creation_enabled: false,
    allocation_port_range: { start: 20000, end: 30000 },
    editable_server_descriptions: true,
    file_edit_limit_bytes: 1048576,
    transfer_batch_timeout_minutes: 60,
  },
  mail: {
    enabled: true,
    account_created: true,
    subuser_added: true,
    subuser_removed: true,
    install_completed: true,
    reinstall_completed: true,
    backup_completed: true,
    restore_completed: true,
    restore_failed: true,
  },
  backup: { backup_throttle_limit: 0, backup_throttle_period_minutes: 0 },
  miscellaneous: {
    avatar_provider: "initials",
    avatar_uploads_enabled: false,
    captcha_enabled: false,
    captcha_provider: "none",
    avatar_providers: ["initials"],
    captcha_providers: ["none"],
  },
  operations: {
    activity_retention_days: 30,
    activity_hide_admin: false,
    webhook_retention_days: 7,
    webhook_timeout_seconds: 10,
    rate_limits: {},
    dashboard_update_entry: true,
  },
  extensions: {
    safe_mode: false,
    development_mode: false,
    import_size_limit_bytes: 1048576,
    hub_url: "",
    hub_username: "",
    hub_token_set: false,
  },
  locks: { read_only: false, demo_mode: false, locked_fields: [] },
} satisfies PanelSettingsResponse

/// The reads the stacked general settings page makes on mount.
function mockAdminSettingsReads() {
  panel.on("GET /api/v1/security/ldap", () => json(null))
  panel.on("GET /api/v1/security/throttle", () => json(null))
  panel.on("GET /api/v1/panel/support-access", () => json(null))
  panel.on("GET /api/v1/settings", () => json(runtimeSettings))
}

/// The reads the security settings cards make on mount.
function mockSecurityReads() {
  panel.on("GET /api/v1/passkeys", () => json(page([])))
  panel.on("GET /api/v1/api-keys", () =>
    json(page([]) satisfies PageOfApiKeyView),
  )
  panel.on("GET /api/v1/sso/identities", () => json(page([])))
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

    expect(
      await screen.findByText("agent", {}, { timeout: 30_000 }),
    ).toBeInTheDocument()
    expect(
      within(screen.getByRole("table")).getByText("online"),
    ).toBeInTheDocument()
    // The last-seen column reads as an age, not as the raw timestamp.
    expect(screen.getByText(/ago|never/)).toBeInTheDocument()
  })

  it("passes node filters and sort parameters to the API", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    await screen.findByText("agent")
    await userEvent.type(screen.getByLabelText("Filter by name"), "alp")
    await userEvent.type(screen.getByLabelText("Filter by tag"), "eu")

    await userEvent.click(screen.getByLabelText("Status"))
    await userEvent.click(
      await screen.findByRole("option", { name: "maintenance" }),
    )

    await userEvent.click(screen.getByLabelText("Kind"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Virtual machine" }),
    )

    await userEvent.click(screen.getByLabelText("Sort by"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Location" }),
    )

    await userEvent.click(screen.getByLabelText("Direction"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Descending" }),
    )

    await userEvent.click(screen.getByRole("button", { name: "Apply filters" }))

    await waitFor(() => {
      const listed = panel.calls.filter(
        (call) => new URL(call.url).pathname === "/api/v1/nodes",
      )
      const last = listed.at(-1)
      expect(last?.url).toBeDefined()
      const params = new URL(last?.url ?? "http://panel.test").searchParams
      expect(params.get("name")).toBe("alp")
      expect(params.get("tag")).toBe("eu")
      expect(params.get("status")).toBe("maintenance")
      expect(params.get("kind")).toBe("vm")
      expect(params.get("sort")).toBe("location")
      expect(params.get("direction")).toBe("desc")
    })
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
  it("lists the administration categories in the admin shell", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const nav = await screen.findByRole("navigation", {
      name: "Administration",
    })

    expect(
      screen.queryByRole("navigation", { name: "Main" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Overview" }),
    ).not.toBeInTheDocument()
    expect(
      await within(nav).findByRole("link", { name: "Nodes" }),
    ).toHaveAttribute("href", "/admin/nodes")

    await userEvent.click(within(nav).getByRole("button", { name: "System" }))
    for (const [label, href] of [
      ["General Settings", "/admin/settings"],
      ["Platform", "/admin/platform"],
      ["Clustering", "/admin/clustering"],
    ]) {
      expect(within(nav).getByRole("link", { name: label })).toHaveAttribute(
        "href",
        href,
      )
    }
  })

  it("shows only the administration categories the caller may use", async () => {
    const limited = {
      ...plain,
      permissions: ["node list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(limited))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const nav = await screen.findByRole("navigation", {
      name: "Administration",
    })

    expect(
      await within(nav).findByRole("link", { name: "Nodes" }),
    ).toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Users" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("button", { name: "Access" }),
    ).not.toBeInTheDocument()

    await userEvent.click(within(nav).getByRole("button", { name: "System" }))
    expect(
      within(nav).getByRole("link", { name: "Clustering" }),
    ).toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "General Settings" }),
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

    expect(await screen.findByText("user@example.com")).toBeInTheDocument()
    expect(screen.getByText("admin@example.com")).toBeInTheDocument()
    expect(screen.getByText("US")).toBeInTheDocument()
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

    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("user@example.com")).toBeInTheDocument()
    expect(within(dialog).getByText("US")).toBeInTheDocument()
    expect(within(dialog).getByText("invitee@example.com")).toBeInTheDocument()
  })
})

describe("the admin media screens", () => {
  it("splits ISOs, OS templates, and media groups into their own screens", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/distributions", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([])))

    renderApp("/admin/media/templates")
    expect(
      await screen.findByRole("heading", { name: "OS Templates" }),
    ).toBeInTheDocument()
  })

  it("opens the ISOs screen and the Media Groups screen", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/isos", () => json(page([])))

    const first = renderApp("/admin/media/isos")
    expect(
      await screen.findByRole("heading", { name: "ISOs" }),
    ).toBeInTheDocument()
    first.unmount()

    panel.on("GET /api/v1/media-groups", () => json(page([])))
    renderApp("/admin/media/groups")
    expect(
      await screen.findByRole("heading", { name: "Media Groups" }),
    ).toBeInTheDocument()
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
      short_id: "alpha001",
      skip_install_scripts: false,
      installed: true,
      docker_labels: {},
      swap_mb: 0,
      io_weight: 500,
      cpu_percent: 0,
      oom_killer: true,
      database_limit: 0,
      allocation_limit: 0,
      backup_limit: 0,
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

    mockAdminSettingsReads()
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings/branding", () => json(settings))
    panel.on("GET /api/v1/sso/providers", () => json(page([provider])))

    renderApp("/admin/settings")

    expect(
      await screen.findByRole(
        "heading",
        { name: "General Settings" },
        { timeout: 30_000 },
      ),
    ).toBeInTheDocument()
    expect(await screen.findByLabelText("Site name")).toHaveValue("Leaf")
    expect(await screen.findByText("github")).toBeInTheDocument()
    expect(screen.queryByRole("tab")).not.toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "LDAP authentication" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Login throttling" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Support access" }),
    ).toBeInTheDocument()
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

    mockAdminSettingsReads()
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

describe("the admin platform screen", () => {
  it("stacks the platform sections without tabs", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/plans/vps", () => json(page([])))
    panel.on("GET /api/v1/plans/user", () => json(page([])))
    panel.on("GET /api/v1/api-credentials", () => json(page([])))
    panel.on("GET /api/v1/notices", () => json(page([])))
    panel.on("GET /api/v1/email/templates", () => json(page([])))
    panel.on("GET /api/v1/email/settings", () => json(null))
    panel.on("GET /api/v1/virtai/settings", () => json(null))
    panel.on("GET /api/v1/recipes", () => json(page([])))
    panel.on("GET /api/v1/hooks", () => json(page([])))

    renderApp("/admin/platform")

    expect(
      await screen.findByRole("heading", { name: "Platform" }),
    ).toBeInTheDocument()
    expect(screen.queryByRole("tab")).not.toBeInTheDocument()
    for (const heading of [
      "VPS plans",
      "API credentials",
      "Notices",
      "Email templates",
      "VirtAI",
      "Recipes",
      "Hooks",
    ]) {
      expect(screen.getByRole("heading", { name: heading })).toBeInTheDocument()
    }
  })

  it("creates a notice addressed to selected users", async () => {
    let createdBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))
    panel.on("GET /api/v1/plans/vps", () => json(page([])))
    panel.on("GET /api/v1/plans/user", () => json(page([])))
    panel.on("GET /api/v1/api-credentials", () => json([]))
    panel.on("GET /api/v1/notices", () => json([]))
    panel.on("GET /api/v1/email/templates", () => json([]))
    panel.on("GET /api/v1/email/settings", () => json(null))
    panel.on("GET /api/v1/virtai/settings", () => json(null))
    panel.on("GET /api/v1/recipes", () => json(page([])))
    panel.on("GET /api/v1/hooks", () => json([]))
    panel.on("POST /api/v1/notices", async (request) => {
      createdBody = (await request.json()) as Record<string, unknown>

      return json(
        {
          id: "notice-1",
          title: "Heads up",
          body: "Read me",
          active: true,
        },
        201,
      )
    })

    renderApp("/admin/platform")

    await screen.findByRole(
      "heading",
      { name: "Platform" },
      { timeout: 30_000 },
    )
    const noticesSection = screen
      .getByRole("heading", { name: "Notices" })
      .closest("section")
    expect(noticesSection).not.toBeNull()
    const noticeForm = within(noticesSection as HTMLElement)
    await userEvent.type(noticeForm.getByLabelText("Title"), "Heads up")
    await userEvent.type(noticeForm.getByLabelText("Body"), "Read me")
    await userEvent.click(noticeForm.getByLabelText("Audience"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Selected users" }),
    )
    await userEvent.click(await noticeForm.findByLabelText("user@example.com"))
    await userEvent.click(
      noticeForm.getByRole("button", { name: "Create notice" }),
    )

    await waitFor(() => {
      expect(createdBody).toBeDefined()
    })
    expect(createdBody).toMatchObject({
      title: "Heads up",
      body: "Read me",
      audience: "users",
      users: [plain.id],
    })
  })

  it("edits an existing notice", async () => {
    let updatedBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))
    panel.on("GET /api/v1/plans/vps", () => json(page([])))
    panel.on("GET /api/v1/plans/user", () => json(page([])))
    panel.on("GET /api/v1/api-credentials", () => json([]))
    panel.on("GET /api/v1/notices", () =>
      json(
        page([
          {
            id: "notice-1",
            title: "Heads up",
            body: "Read me",
            active: true,
            audience: "all",
            users: [],
          },
        ]),
      ),
    )
    panel.on("GET /api/v1/email/templates", () => json([]))
    panel.on("GET /api/v1/email/settings", () => json(null))
    panel.on("GET /api/v1/virtai/settings", () => json(null))
    panel.on("GET /api/v1/recipes", () => json(page([])))
    panel.on("GET /api/v1/hooks", () => json([]))
    panel.on("PATCH /api/v1/notices/notice-1", async (request) => {
      updatedBody = (await request.json()) as Record<string, unknown>

      return json({
        id: "notice-1",
        title: "Updated",
        body: "New body",
        active: true,
        audience: "users",
        users: [plain.id],
      })
    })

    renderApp("/admin/platform")

    await screen.findByRole(
      "heading",
      { name: "Platform" },
      { timeout: 30_000 },
    )
    const noticesSection = screen
      .getByRole("heading", { name: "Notices" })
      .closest("section")
    expect(noticesSection).not.toBeNull()
    const noticeForm = within(noticesSection as HTMLElement)
    await userEvent.click(
      await noticeForm.findByRole("button", { name: "Edit" }),
    )
    const title = noticeForm.getByLabelText("Title")
    expect(title).toHaveValue("Heads up")
    await userEvent.clear(title)
    await userEvent.type(title, "Updated")
    const body = noticeForm.getByLabelText("Body")
    await userEvent.clear(body)
    await userEvent.type(body, "New body")
    await userEvent.click(noticeForm.getByLabelText("Audience"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Selected users" }),
    )
    await userEvent.click(await noticeForm.findByLabelText("user@example.com"))
    await userEvent.click(
      noticeForm.getByRole("button", { name: "Save notice" }),
    )

    await waitFor(() => {
      expect(updatedBody).toBeDefined()
    })
    expect(updatedBody).toEqual({
      title: "Updated",
      body: "New body",
      audience: "users",
      users: [plain.id],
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

const auditEntry = {
  id: "6a1c1f1e-0000-4000-8000-0000000000a1",
  event_id: "6a1c1f1e-0000-4000-8000-0000000000a2",
  sequence: 42,
  occurred_at: "2026-12-16T10:00:00Z",
  recorded_at: "2026-12-16T10:00:01Z",
  category: "server",
  event: "server.updated",
  outcome: "success",
  actor: {
    kind: "user",
    id: admin.id,
    label: "admin@example.com",
    role: "Root Admin",
    auth_method: "api_key",
    token_id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  },
  organization_id: "6a1c1f1e-0000-4000-8000-0000000000d1",
  server_id: "6a1c1f1e-0000-4000-8000-0000000000e1",
  node_id: node.id,
  subjects: [
    {
      kind: "server",
      id: "6a1c1f1e-0000-4000-8000-0000000000e1",
      label: "alpha",
    },
  ],
  changes: [
    { field: "memory_mb", previous: 1024, current: 2048, redacted: false },
    { field: "password", redacted: true },
  ],
  properties: { reason: "resize" },
  ip: "203.0.113.7",
  user_agent: "Test Browser",
  correlation_id: "6a1c1f1e-0000-4000-8000-0000000000c1",
  intent_id: null,
  source: "panel",
  prev_hash: null,
  hash: "abc123",
} satisfies AuditEntryView

const securityEntry = {
  ...auditEntry,
  id: "6a1c1f1e-0000-4000-8000-0000000000a3",
  event_id: "6a1c1f1e-0000-4000-8000-0000000000a4",
  sequence: 41,
  category: "security",
  event: "security.login.failed",
  outcome: "failure",
  changes: [],
} satisfies AuditEntryView

describe("the admin audit logs screen", () => {
  it("lists entries, exposes its navigation link, and filters on the server", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/logs", (request) => {
      const category = new URL(request.url).searchParams.get("category")

      return json({
        data: category === "security" ? [securityEntry] : [auditEntry],
        meta: { next_cursor: null },
      })
    })

    renderApp("/admin/audit-logs")

    expect(
      await screen.findByRole("heading", { name: "Audit Logs" }),
    ).toBeInTheDocument()
    const nav = await screen.findByRole("navigation", {
      name: "Administration",
    })
    expect(
      within(nav).getByRole("link", { name: "Audit Logs" }),
    ).toHaveAttribute("href", "/admin/audit-logs")
    expect(await screen.findByText("server.updated")).toBeInTheDocument()

    await userEvent.type(screen.getByLabelText("Category"), "security")
    await userEvent.click(screen.getByRole("button", { name: "Filter" }))

    expect(await screen.findByText("security.login.failed")).toBeInTheDocument()
    expect(screen.queryByText("server.updated")).not.toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          call.url.includes("/api/v1/logs") &&
          new URL(call.url).searchParams.get("category") === "security",
      ),
    ).toBe(true)
  })

  it("loads the next page with the cursor", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/logs", (request) => {
      const cursor = new URL(request.url).searchParams.get("cursor")

      if (cursor === null) {
        return json({
          data: [auditEntry],
          meta: { next_cursor: 42 },
        })
      }

      return json({
        data: [securityEntry],
        meta: { next_cursor: null },
      })
    })

    renderApp("/admin/audit-logs")

    expect(await screen.findByText("server.updated")).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Load more" }))

    expect(await screen.findByText("security.login.failed")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) => new URL(call.url).searchParams.get("cursor") === "42",
      ),
    ).toBe(true)
  })

  it("shows the entry detail with actor, subjects, changes, and outcome", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/logs", () =>
      json({ data: [auditEntry], meta: { next_cursor: null } }),
    )
    panel.on(`GET /api/v1/logs/${auditEntry.id}`, () => json(auditEntry))

    renderApp("/admin/audit-logs")

    expect(await screen.findByText("server.updated")).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Details" }))

    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("admin@example.com")).toBeInTheDocument()
    expect(within(dialog).getByText("Root Admin")).toBeInTheDocument()
    expect(within(dialog).getByText(/alpha/)).toBeInTheDocument()
    expect(within(dialog).getByText("memory_mb")).toBeInTheDocument()
    expect(within(dialog).getByText("1024")).toBeInTheDocument()
    expect(within(dialog).getByText("2048")).toBeInTheDocument()
    expect(
      within(dialog).getByText("Secret value redacted"),
    ).toBeInTheDocument()
    expect(dialog).toHaveTextContent("resize")
    expect(within(dialog).getByText("203.0.113.7")).toBeInTheDocument()
    expect(within(dialog).getByText("Test Browser")).toBeInTheDocument()
    expect(
      within(dialog).getByText(auditEntry.correlation_id),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText(auditEntry.actor.token_id ?? ""),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText(auditEntry.organization_id ?? ""),
    ).toBeInTheDocument()
    expect(within(dialog).getByText("success")).toBeInTheDocument()
    expect(
      within(dialog).queryByRole("button", { name: /delete|prune|edit/i }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) =>
        call.url.endsWith(`/api/v1/logs/${auditEntry.id}`),
      ),
    ).toBe(true)
  })

  it("renders no delete, prune, or edit controls", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/logs", () =>
      json({ data: [auditEntry], meta: { next_cursor: null } }),
    )

    renderApp("/admin/audit-logs")

    expect(await screen.findByText("server.updated")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /delete|prune|edit/i }),
    ).not.toBeInTheDocument()
    expect(screen.queryByText(/prune/i)).not.toBeInTheDocument()
  })

  it("hides the Audit Logs section without log list", async () => {
    const limited = {
      ...plain,
      permissions: ["node list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(limited))
    panel.on("GET /api/v1/nodes", () => json(page([])))

    renderApp("/admin/nodes")

    const nav = await screen.findByRole("navigation", {
      name: "Administration",
    })
    expect(
      await within(nav).findByRole("link", { name: "Nodes" }),
    ).toBeInTheDocument()
    expect(
      within(nav).queryByRole("button", { name: "Operations" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Audit Logs" }),
    ).not.toBeInTheDocument()
  })

  it("keeps an administrator without log list out of the audit route", async () => {
    const limited = {
      ...plain,
      permissions: ["node list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(limited))
    panel.on("GET /api/v1/nodes", () => json(page([])))
    panel.on("GET /api/v1/notices", () => json([]))

    renderApp("/admin/audit-logs")

    expect(
      await screen.findByRole("heading", { name: "Administration" }),
    ).toBeInTheDocument()
    expect(panel.calls.some((call) => call.url.includes("/api/v1/logs"))).toBe(
      false,
    )
  })
})

describe("the admin operations screen", () => {
  it("shows tasks and alerts without an audit table or prune form", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/tasks", () =>
      json(
        page([
          {
            id: "task-1",
            task_type: "provision",
            subject: "server-1",
            status: "running",
            progress: 50,
            error: null,
          },
        ]),
      ),
    )
    panel.on("GET /api/v1/alerts", () =>
      json(
        page([
          {
            id: "alert-1",
            kind: "cpu",
            severity: "warning",
            message: "High load",
            active: true,
          },
        ]),
      ),
    )

    renderApp("/admin/operations")

    expect(
      await screen.findByRole("heading", { name: "Operations" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("provision")).toBeInTheDocument()
    expect(await screen.findByText("High load")).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Audit logs" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /prune/i }),
    ).not.toBeInTheDocument()
    expect(screen.queryByText("Prune before")).not.toBeInTheDocument()
    expect(panel.calls.some((call) => call.url.includes("/api/v1/logs"))).toBe(
      false,
    )
  })
})
