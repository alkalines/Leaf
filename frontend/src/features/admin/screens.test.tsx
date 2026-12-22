import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  AuditEntryView,
  BrandingView,
  InvitationView,
  IpPoolView,
  Ipv6SubnetView,
  IsoView,
  MediaGroupView,
  MemberView,
  NodeGroupView,
  NodeView,
  OrganizationView,
  PageOfDeviceSessionView,
  PanelSettingsResponse,
  PermissionCatalogView,
  PoolIpView,
  ProviderView,
  PublicBrandingView,
  RoleView,
  ServerView,
  TemplateView,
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
  allowed_storage_parents: [],
  data_endpoint: {
    public_base_url: "https://127.0.0.1:7172",
    console_url: null,
    files_url: null,
    listen_address: "127.0.0.1:7172",
    tls: "external",
    relay_policy: "fallback",
  },
  data_roots: {
    volumes: "/var/lib/leaf/volumes",
    backups: "/var/lib/leaf/backups",
    archives: "/var/lib/leaf/archives",
    temp: "/var/lib/leaf/tmp",
    media: "/var/lib/leaf/media",
  },
  incus: {},
  location_inventory: [] as unknown as NodeView["location_inventory"],
  pool_inventory: [] as unknown as NodeView["pool_inventory"],
  reported_instances: [] as unknown as NodeView["reported_instances"],
  storage_locations: [] as unknown as NodeView["storage_locations"],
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

/// The reads the merged Panel Settings screen makes on mount.
function mockPanelSettingsReads() {
  mockAdminSettingsReads()
  panel.on("GET /api/v1/panel/hostname", () => json(null))
  panel.on("GET /api/v1/panel/info", () => json(null))
  panel.on("GET /api/v1/panel/operations", () => json(null))
  panel.on("GET /api/v1/panel/update/status", () => json(null))
  panel.on("GET /api/v1/panel/certificate", () => json(null))
  panel.on("GET /api/v1/panel/license", () => json(null))
  panel.on("GET /api/v1/panel/cloud-setup", () => json(null))
  panel.on("GET /api/v1/notices", () => json(page([])))
  panel.on("GET /api/v1/email/templates", () => json(page([])))
  panel.on("GET /api/v1/email/settings", () => json(null))
  panel.on("GET /api/v1/hooks", () => json(page([])))
}

/// The reads the Virtualization Settings screen makes on mount.
function mockVirtualizationReads() {
  panel.on("GET /api/v1/recipes", () => json(page([])))
  panel.on("GET /api/v1/node-groups", () => json(page([])))
  panel.on("GET /api/v1/server-groups", () => json(page([])))
  panel.on("GET /api/v1/imports", () => json(page([])))
  panel.on("GET /api/v1/baremetal", () => json(page([])))
  panel.on("GET /api/v1/load-balancers", () => json(page([])))
  panel.on("GET /api/v1/passthrough", () => json(page([])))
}

/// The reads the security settings cards make on mount.
function mockSecurityReads() {
  panel.on("GET /api/v1/passkeys", () => json(page([])))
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
    expect(screen.getByRole("link", { name: "agent" })).toHaveAttribute(
      "href",
      `/admin/nodes/${node.id}`,
    )
    // The last-seen column reads as an age, not as the raw timestamp.
    expect(screen.getByText(/ago|never/)).toBeInTheDocument()
  })

  it("passes structured node filters to the API", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    await screen.findByText("agent")
    await userEvent.click(
      screen.getByRole("button", { name: "Advanced search" }),
    )
    const filters = await screen.findByRole("dialog")
    await userEvent.click(
      within(filters).getByRole("combobox", { name: "Field 1" }),
    )
    await userEvent.click(
      await screen.findByRole("option", { name: "Location" }),
    )
    await userEvent.type(
      within(filters).getByRole("textbox", { name: "Value 1" }),
      "e2e",
    )
    await userEvent.click(
      within(filters).getByRole("button", { name: "Apply filters" }),
    )

    await waitFor(() => {
      const listed = panel.calls.filter(
        (call) => new URL(call.url).pathname === "/api/v1/nodes",
      )
      const last = listed.at(-1)
      expect(last?.url).toBeDefined()
      const url = new URL(last?.url ?? "http://panel.test")
      expect(JSON.parse(url.searchParams.get("filter") ?? "{}")).toEqual({
        combinator: "and",
        rules: [{ field: "location", op: "contains", value: "e2e" }],
      })
      expect(url.searchParams.get("page")).toBe("1")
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

    expect(
      within(nav).getByRole("link", { name: "Databases" }),
    ).toHaveAttribute("href", "/admin/databases")
    expect(
      within(nav).queryByRole("link", { name: "Mounts" }),
    ).not.toBeInTheDocument()
    await userEvent.click(within(nav).getByRole("button", { name: "Settings" }))
    for (const [label, href] of [
      ["Panel Settings", "/admin/settings"],
      ["Authentication", "/admin/settings/authentication"],
      ["Mail", "/admin/settings/mail"],
      ["Virtualization Settings", "/admin/settings/virtualization"],
      ["Container Settings", "/admin/settings/containers"],
      ["Limits & Security", "/admin/settings/limits"],
      ["API Credentials", "/admin/settings/api-credentials"],
      ["Access Controls", "/admin/settings/access-controls"],
    ]) {
      expect(within(nav).getByRole("link", { name: label })).toHaveAttribute(
        "href",
        href,
      )
    }
    expect(
      within(nav).queryByRole("link", { name: "Extensions" }),
    ).not.toBeInTheDocument()
    await userEvent.click(
      within(nav).getByRole("button", { name: "Monitoring" }),
    )
    for (const [label, href] of [
      ["Audit Logs", "/admin/audit-logs"],
      ["Health", "/admin/health"],
      ["Webhooks", "/admin/webhooks"],
    ]) {
      expect(within(nav).getByRole("link", { name: label })).toHaveAttribute(
        "href",
        href,
      )
    }
    await userEvent.click(within(nav).getByRole("button", { name: "Servers" }))
    expect(within(nav).getByRole("link", { name: "Eggs" })).toHaveAttribute(
      "href",
      "/admin/eggs",
    )
    expect(
      within(nav).queryByRole("link", { name: "Docker Images" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("button", { name: "System" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("button", { name: "Media" }),
    ).not.toBeInTheDocument()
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
      within(nav).queryByRole("button", { name: "Directory" }),
    ).not.toBeInTheDocument()

    await userEvent.click(within(nav).getByRole("button", { name: "Settings" }))
    expect(
      within(nav).getByRole("link", { name: "Virtualization Settings" }),
    ).toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Panel Settings" }),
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

    const table = await screen.findByRole("table")
    expect(
      await within(table).findByText("user@example.com"),
    ).toBeInTheDocument()
    expect(within(table).getByText("admin@example.com")).toBeInTheDocument()
    expect(
      within(table).getByRole("img", { name: "user@example.com" }),
    ).toBeInTheDocument()
  })

  it("pages and searches the account list on the server", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () =>
      json({
        data: [admin, plain],
        meta: { page: 1, per_page: 50, total: 120 },
      }),
    )
    panel.on("GET /api/v1/roles", () => json(page([])))

    renderApp("/admin/users")

    await screen.findByText("user@example.com")
    expect(screen.getByText("1 - 50 of 120")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Search" }))
    await userEvent.type(
      screen.getByRole("searchbox", { name: "Search Accounts" }),
      "user",
    )

    await waitFor(() => {
      expect(
        panel.calls.some((call) => {
          const url = new URL(call.url)
          return (
            url.pathname === "/api/v1/users" &&
            url.searchParams.get("search") === "user" &&
            url.searchParams.get("page") === "1"
          )
        }),
      ).toBe(true)
    })

    await userEvent.click(
      screen.getByRole("button", { name: "Go to next page" }),
    )

    await waitFor(() => {
      expect(
        panel.calls.some((call) => {
          const url = new URL(call.url)
          return (
            url.pathname === "/api/v1/users" &&
            url.searchParams.get("search") === "user" &&
            url.searchParams.get("page") === "2"
          )
        }),
      ).toBe(true)
    })
  })

  it("creates an account from the add user sheet", async () => {
    let body: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin])))
    panel.on("GET /api/v1/roles", () => json(page([])))
    panel.on("POST /api/v1/users", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json({ ...plain, email: "new@example.com" }, 201)
    })

    renderApp("/admin/users")

    await screen.findByText("admin@example.com")
    await userEvent.click(screen.getByRole("button", { name: "Add user" }))

    const dialog = await screen.findByRole("dialog")
    await userEvent.type(
      within(dialog).getByLabelText("Email"),
      "new@example.com",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Password"),
      "secret-pass-123",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Create" }),
    )

    await waitFor(() => {
      expect(body?.email).toBe("new@example.com")
    })
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
    })
  })

  it("edits a user profile and roles from the row actions menu", async () => {
    const role = {
      id: "6a1c1f1e-0000-4000-8000-0000000000c1",
      name: "Operators",
      permissions: ["node list"],
      node_ids: null,
      built_in: false,
      assigned_users: 0,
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
  const rootRole = {
    id: "6a1c1f1e-0000-4000-8000-0000000000c0",
    name: "Root Admin",
    permissions: ["root admin"],
    node_ids: null,
    built_in: true,
    assigned_users: 1,
  } satisfies RoleView & { assigned_users: number }
  const operators = {
    id: "6a1c1f1e-0000-4000-8000-0000000000c1",
    name: "Operators",
    permissions: ["node list", "node view"],
    node_ids: null,
    built_in: false,
    assigned_users: 2,
  } satisfies RoleView & { assigned_users: number }
  const catalog = {
    groups: [
      { resource: "node", permissions: ["node list", "node view"] },
      {
        resource: "server",
        permissions: ["server list", "server view", "server create"],
      },
    ],
  } satisfies PermissionCatalogView

  function mockAccessReads(roles: (RoleView & { assigned_users: number })[]) {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/permissions", () => json(catalog))
    panel.on("GET /api/v1/roles", () => json(page(roles)))
  }

  it("lists roles in one table with permission and user counts", async () => {
    mockAccessReads([rootRole, operators])

    renderApp("/admin/settings/access-controls")

    expect(
      await screen.findByRole("heading", { name: "Access Control" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("Root Admin")).toBeInTheDocument()
    expect(screen.getByText("Operators")).toBeInTheDocument()
    expect(screen.getByText("Permanent")).toBeInTheDocument()
    expect(screen.getByText("All permissions")).toBeInTheDocument()
    expect(screen.getByText("2 permissions")).toBeInTheDocument()
    expect(screen.getByText("1 user")).toBeInTheDocument()
    expect(screen.getByText("2 users")).toBeInTheDocument()
    expect(screen.queryByText("Permission catalog")).not.toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Assignments" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Actions for Root Admin" }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Actions for Operators" }),
    ).toBeInTheDocument()
  })

  it("creates a role with grouped permissions and a region node restriction", async () => {
    const europe = [
      {
        ...node,
        id: "6a1c1f1e-0000-4000-8000-0000000000a1",
        name: "eu-1",
        location: "Europe",
      },
      {
        ...node,
        id: "6a1c1f1e-0000-4000-8000-0000000000a2",
        name: "eu-2",
        location: "Europe",
      },
    ]
    const america = {
      ...node,
      id: "6a1c1f1e-0000-4000-8000-0000000000a3",
      name: "us-1",
      location: "United States",
    }

    mockAccessReads([rootRole])
    panel.on("GET /api/v1/nodes", () => json(page([...europe, america])))
    panel.on("POST /api/v1/roles", () => json(operators, 201))

    renderApp("/admin/settings/access-controls")

    await userEvent.click(
      await screen.findByRole("button", { name: "New role" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Name"), "Operators")

    const nodeGroup = within(sheet).getByRole("group", { name: "Node" })
    expect(within(nodeGroup).getByText("0")).toBeInTheDocument()
    await userEvent.click(
      within(nodeGroup).getByRole("checkbox", { name: "Node" }),
    )
    expect(within(nodeGroup).getByText("2")).toBeInTheDocument()
    const serverGroup = within(sheet).getByRole("group", { name: "Server" })
    await userEvent.click(
      within(serverGroup).getByRole("checkbox", { name: "Create" }),
    )

    await userEvent.click(within(sheet).getByLabelText("Node restriction"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Europe (2 nodes)" }),
    )

    expect(
      within(sheet).getByRole("button", { name: "Remove eu-1" }),
    ).toBeInTheDocument()
    expect(
      within(sheet).getByRole("button", { name: "Remove eu-2" }),
    ).toBeInTheDocument()
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Remove eu-2" }),
    )

    await userEvent.click(within(sheet).getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname === "/api/v1/roles",
        ),
      ).toBe(true)
    })
    const call = panel.calls.find(
      (call) =>
        call.method === "POST" &&
        new URL(call.url).pathname === "/api/v1/roles",
    )
    if (!call) {
      throw new Error("expected a POST /api/v1/roles request")
    }
    const body = await call.json()
    expect(body).toEqual({
      name: "Operators",
      permissions: expect.arrayContaining([
        "node list",
        "node view",
        "server create",
      ]),
      node_ids: [europe[0].id],
    })
  })

  it("edits a role's permissions and node restriction from the row actions menu", async () => {
    const restricted = { ...operators, node_ids: [node.id] }
    mockAccessReads([restricted])
    panel.on("GET /api/v1/nodes", () => json(page([node])))
    panel.on(`PATCH /api/v1/roles/${restricted.id}`, () =>
      json({ ...restricted, permissions: ["node view"], node_ids: null }),
    )

    renderApp("/admin/settings/access-controls")

    await userEvent.click(
      await screen.findByRole("button", { name: "Actions for Operators" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }))
    const sheet = await screen.findByRole("dialog")
    expect(within(sheet).getByLabelText("Name")).toHaveValue("Operators")
    const nodeGroup = within(sheet).getByRole("group", { name: "Node" })
    expect(
      within(nodeGroup).getByRole("checkbox", { name: "List" }),
    ).toBeChecked()
    await userEvent.click(
      within(nodeGroup).getByRole("checkbox", { name: "List" }),
    )
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Remove agent" }),
    )
    await userEvent.click(within(sheet).getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "PATCH" &&
            new URL(call.url).pathname === `/api/v1/roles/${restricted.id}`,
        ),
      ).toBe(true)
    })
    const call = panel.calls.find(
      (call) =>
        call.method === "PATCH" &&
        new URL(call.url).pathname === `/api/v1/roles/${restricted.id}`,
    )
    if (!call) {
      throw new Error("expected a PATCH /api/v1/roles request")
    }
    const body = await call.json()
    expect(body).toEqual({
      name: "Operators",
      permissions: ["node view"],
      node_ids: null,
    })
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
    panel.on("GET /api/v1/sso/providers", () => json(page([])))

    renderApp("/admin/organizations")

    expect(
      await screen.findByRole("heading", { name: "Organizations" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("Acme")).toBeInTheDocument()
    expect(screen.getByText("acme")).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Acme" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Inspect" }))

    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("user@example.com")).toBeInTheDocument()
    expect(
      within(dialog).getByRole("img", { name: "user@example.com" }),
    ).toBeInTheDocument()
    expect(within(dialog).getByText("invitee@example.com")).toBeInTheDocument()
    expect(
      within(dialog).getByRole("heading", { name: "Organization SSO" }),
    ).toBeInTheDocument()
  })

  it("adds an organization SSO provider from the organization sheet", async () => {
    const organization = {
      id: "6a1c1f1e-0000-4000-8000-0000000000d1",
      name: "Acme",
      slug: "acme",
    } satisfies OrganizationView
    let created: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/admin/organizations", () =>
      json(page([organization])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/members`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/invitations`, () =>
      json(page([])),
    )
    panel.on("GET /api/v1/users", () => json(page([admin])))
    panel.on("GET /api/v1/sso/providers", () => json(page([])))
    panel.on("POST /api/v1/sso/providers", async (request) => {
      created = (await request.json()) as Record<string, unknown>

      return json(
        {
          id: "6a1c1f1e-0000-4000-8000-0000000000f1",
          kind: "organization",
          provider_id: "acme-sso",
          issuer: "https://idp.acme.example.com",
          client_id: "acme-client",
          scopes: ["openid", "email", "profile"],
          callback_url: "https://panel.example.com/auth/callback",
          enabled: true,
          organization_id: organization.id,
        },
        201,
      )
    })

    renderApp("/admin/organizations")

    expect(
      await screen.findByRole("heading", { name: "Organizations" }),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("button", { name: "Actions for Acme" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Inspect" }))
    const dialog = await screen.findByRole("dialog")
    await userEvent.type(
      within(dialog).getByLabelText("Provider id"),
      "acme-sso",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Issuer"),
      "https://idp.acme.example.com",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Client id"),
      "acme-client",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Client secret"),
      "acme-secret",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Callback URL"),
      "https://panel.example.com/auth/callback",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add provider" }),
    )

    await waitFor(() => {
      expect(created).toMatchObject({
        kind: "organization",
        provider_id: "acme-sso",
        issuer: "https://idp.acme.example.com",
        client_id: "acme-client",
        client_secret: "acme-secret",
        callback_url: "https://panel.example.com/auth/callback",
        organization_id: organization.id,
        enabled: true,
      })
    })
  })

  it("hides organization SSO without SSO read permission", async () => {
    const organization = {
      id: "6a1c1f1e-0000-4000-8000-0000000000d1",
      name: "Acme",
      slug: "acme",
    } satisfies OrganizationView
    const organizationAdmin = {
      ...admin,
      is_admin: false,
      roles: [],
      permissions: ["organization list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(organizationAdmin))
    panel.on("GET /api/v1/admin/organizations", () =>
      json(page([organization])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/members`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/invitations`, () =>
      json(page([])),
    )
    panel.on("GET /api/v1/users", () => json(page([organizationAdmin])))

    renderApp("/admin/organizations")

    await userEvent.click(
      await screen.findByRole("button", { name: "Actions for Acme" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Inspect" }))
    const dialog = await screen.findByRole("dialog")
    expect(
      within(dialog).queryByRole("heading", { name: "Organization SSO" }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) => call.url.includes("/api/v1/sso/providers")),
    ).toBe(false)
  })
})

describe("the admin operating systems screen", () => {
  it("lists local templates and ISOs with artwork and visibility media groups", async () => {
    const group = {
      id: "group-1",
      name: "Staff",
      member_count: 1,
    } satisfies MediaGroupView
    const template = {
      id: "t1",
      name: "Ubuntu 24.04",
      description: "",
      distribution: "Ubuntu",
      version: "24.04",
      variant: "default",
      alias: null,
      architecture: "x86_64",
      format: "qcow2",
      kind: "vm",
      status: "ready",
      enabled: true,
      available: true,
      media_group: null,
      download_mode: "dynamic",
    } satisfies TemplateView
    const customTemplate = {
      ...template,
      id: "t2",
      name: "Custom",
      distribution: "Unknown",
      version: "1.0",
      variant: "minimal",
      alias: "custom/1.0",
      format: "tar",
      kind: "container",
      media_group: group.id,
      download_mode: "all_nodes",
    } satisfies TemplateView
    const iso = {
      id: "i1",
      name: "Debian 12",
      distribution: "Debian",
      architecture: "x86_64",
      status: "ready",
      personal: false,
      size_bytes: 1,
      media_group: null,
    } satisfies IsoView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () =>
      json(page([template, customTemplate])),
    )
    panel.on("GET /api/v1/isos", () => json(page([iso])))
    panel.on("GET /api/v1/media-groups", () => json(page([group])))

    renderApp("/admin/servers/operating-systems")

    expect(
      await screen.findByRole("heading", { name: "Operating Systems" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Local templates" }),
    ).toBeInTheDocument()
    expect(screen.getByRole("heading", { name: "ISOs" })).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "OS Templates" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Distributions" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Incus images" }),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole("tab")).not.toBeInTheDocument()
    await waitFor(
      () => {
        expect(screen.getByAltText("Ubuntu artwork")).toBeInTheDocument()
        expect(
          screen.getByAltText("Generic operating system"),
        ).toBeInTheDocument()
        expect(screen.getByAltText("Debian artwork")).toBeInTheDocument()
      },
      { timeout: 3000 },
    )
    expect(screen.getByText("custom/1.0")).toBeInTheDocument()
    expect(screen.getByText("minimal")).toBeInTheDocument()
    expect(screen.getByText("Staff")).toBeInTheDocument()
    expect(screen.queryByText("Media group artwork")).not.toBeInTheDocument()
    expect(
      screen.getByRole("columnheader", { name: "Download" }),
    ).toBeInTheDocument()
    expect(screen.getByText("Dynamic")).toBeInTheDocument()
    expect(screen.getByText("All nodes")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Media groups" }))
    const dialog = await screen.findByRole("dialog")
    expect(
      within(dialog).getByRole("heading", { name: "Media groups" }),
    ).toBeInTheDocument()
    expect(within(dialog).queryByText("Artwork")).not.toBeInTheDocument()
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add group" }),
    )
    expect(within(dialog).getByLabelText("Name")).toBeInTheDocument()
    expect(
      within(dialog).queryByLabelText("Artwork URL"),
    ).not.toBeInTheDocument()
  })

  it("deletes a local template from its row action after confirmation", async () => {
    const template = {
      id: "t1",
      name: "Ubuntu 24.04",
      description: "",
      distribution: "Ubuntu",
      version: "24.04",
      variant: "default",
      alias: null,
      architecture: "x86_64",
      format: "qcow2",
      kind: "vm",
      status: "ready",
      enabled: true,
      available: true,
      media_group: null,
      download_mode: "dynamic",
    } satisfies TemplateView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([template])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([])))
    panel.on(
      "DELETE /api/v1/templates/t1",
      () => new Response(null, { status: 204 }),
    )

    renderApp("/admin/servers/operating-systems")

    await screen.findByText("Ubuntu 24.04")
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Ubuntu 24.04" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))
    const confirm = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(confirm).getByRole("button", { name: "Delete" }),
    )

    expect(
      panel.calls.some(
        (call) =>
          call.method === "DELETE" && call.url.endsWith("/api/v1/templates/t1"),
      ),
    ).toBe(true)
  })

  it("adds a local template from a URL with manual metadata", async () => {
    const group = {
      id: "group-1",
      name: "Staff",
      member_count: 1,
    } satisfies MediaGroupView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([group])))
    panel.on("GET /api/v1/nodes/placement", () => json(page([])))
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/templates", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json(
        {
          id: "t3",
          name: "alpine-rootfs.tar",
          description: "",
          distribution: "Alpine",
          version: "3.22",
          variant: "default",
          alias: null,
          architecture: "x86_64",
          format: "tar",
          kind: "container",
          status: "pending",
          enabled: true,
          available: false,
          media_group: group.id,
          download_mode: "all_nodes",
        },
        201,
      )
    })

    renderApp("/admin/servers/operating-systems")

    await screen.findByRole("heading", { name: "Operating Systems" })
    await userEvent.click(
      screen.getByRole("button", { name: "Add local template" }),
    )
    const sheet = await screen.findByRole("dialog")
    expect(
      within(sheet).getByRole("heading", { name: "Add local template" }),
    ).toBeInTheDocument()
    expect(within(sheet).queryByLabelText("Name")).not.toBeInTheDocument()
    await userEvent.click(within(sheet).getByRole("button", { name: "URL" }))
    expect(within(sheet).getByLabelText("Distribution")).toBeInTheDocument()
    await userEvent.type(
      within(sheet).getByLabelText("Name"),
      "alpine-rootfs.tar",
    )
    await userEvent.type(within(sheet).getByLabelText("Distribution"), "Alpine")
    await userEvent.type(within(sheet).getByLabelText("Release"), "3.22")
    await userEvent.type(within(sheet).getByLabelText("Variant"), "default")
    await userEvent.type(
      within(sheet).getByLabelText("Source URL"),
      "https://example.test/alpine.tar",
    )
    await userEvent.clear(within(sheet).getByLabelText("Format"))
    await userEvent.type(within(sheet).getByLabelText("Format"), "tar")
    await userEvent.click(within(sheet).getByLabelText("Kind"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Container" }),
    )
    await userEvent.click(within(sheet).getByLabelText("Media group"))
    await userEvent.click(await screen.findByRole("option", { name: "Staff" }))
    await userEvent.click(within(sheet).getByRole("button", { name: "Add" }))

    await waitFor(() => {
      expect(body.name).toBe("alpine-rootfs.tar")
    })
    expect(body).toEqual({
      name: "alpine-rootfs.tar",
      distribution: "Alpine",
      version: "3.22",
      variant: "default",
      architecture: "x86_64",
      format: "tar",
      kind: "container",
      source: "https://example.test/alpine.tar",
      source_kind: "url",
      download_mode: "all_nodes",
      media_group: "group-1",
    })
  })

  it("redirects old media routes to Operating Systems", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([])))

    renderApp("/admin/media/templates")

    expect(
      await screen.findByRole("heading", { name: "Operating Systems" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Local templates" }),
    ).toBeInTheDocument()
    expect(screen.getByRole("heading", { name: "ISOs" })).toBeInTheDocument()
  })

  it("auto-fills and posts a local template from an Incus image", async () => {
    const offlineNode = {
      ...node,
      id: "6a1c1f1e-0000-4000-8000-0000000000a1",
      name: "offline-node",
      status: "offline",
    }
    const onlineNode = {
      ...node,
      id: "6a1c1f1e-0000-4000-8000-0000000000a2",
      name: "online-node",
      status: "online",
    }
    const debian = {
      alias: "debian/12",
      distribution: "Debian",
      release: "bookworm",
      variant: "default",
      architecture: "amd64",
      vm: true,
      container: true,
    }
    const alpine = {
      alias: "alpine/3.22",
      distribution: "Alpine",
      release: "3.22",
      variant: "minimal",
      architecture: "arm64",
      vm: false,
      container: true,
    }

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([])))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([offlineNode, onlineNode])),
    )
    panel.on(`GET /api/v1/nodes/${onlineNode.id}/os-images`, () =>
      json(page([debian, alpine])),
    )
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/templates", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json(
        {
          id: "t4",
          name: "debian/12",
          description: "",
          distribution: "Debian",
          version: "bookworm",
          variant: "cloud",
          alias: "debian/12",
          architecture: "x86_64",
          format: "qcow2",
          kind: "vm",
          status: "pending",
          enabled: true,
          available: false,
          media_group: null,
          download_mode: "dynamic",
        },
        201,
      )
    })

    renderApp("/admin/servers/operating-systems")

    await screen.findByRole("heading", { name: "Operating Systems" })
    await userEvent.click(
      screen.getByRole("button", { name: "Add local template" }),
    )
    const sheet = await screen.findByRole("dialog")
    expect(within(sheet).queryByLabelText("Name")).not.toBeInTheDocument()
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Incus Image" }),
    )
    const picker = await screen.findByRole("dialog", {
      name: "Choose an Incus image",
    })
    await waitFor(() => {
      expect(
        within(picker).getByRole("combobox", { name: "Node" }),
      ).toHaveTextContent("online-node")
    })
    expect(
      panel.calls.some((call) => {
        const url = new URL(call.url)

        return (
          url.pathname === `/api/v1/nodes/${onlineNode.id}/os-images` &&
          url.searchParams.get("per_page") === "200"
        )
      }),
    ).toBe(true)

    await userEvent.type(
      within(picker).getByLabelText("Search images"),
      "alpine",
    )
    expect(
      within(picker).queryByRole("button", { name: /Debian bookworm/ }),
    ).not.toBeInTheDocument()
    await userEvent.click(
      within(picker).getByRole("button", { name: /Alpine 3.22/ }),
    )
    expect(
      screen.queryByRole("dialog", { name: "Choose an Incus image" }),
    ).not.toBeInTheDocument()
    expect(within(sheet).getByText("Alpine 3.22")).toBeInTheDocument()
    expect(
      within(sheet).getByRole("button", { name: "Change image" }),
    ).toBeInTheDocument()
    expect(
      within(sheet).queryByLabelText("Distribution"),
    ).not.toBeInTheDocument()

    await userEvent.click(
      within(sheet).getByRole("button", { name: "Advanced settings" }),
    )
    expect(within(sheet).getByLabelText("Distribution")).toHaveValue("Alpine")
    expect(within(sheet).getByLabelText("Release")).toHaveValue("3.22")
    expect(within(sheet).getByLabelText("Variant")).toHaveValue("minimal")
    expect(within(sheet).getByLabelText("Architecture")).toHaveValue("aarch64")
    expect(within(sheet).getByLabelText("Format")).toHaveValue("tar")
    expect(within(sheet).getByLabelText("Kind")).toHaveTextContent("Container")
    expect(within(sheet).getByLabelText("Source")).toHaveValue("alpine/3.22")

    await userEvent.click(
      within(sheet).getByRole("button", { name: "Change image" }),
    )
    const reopened = await screen.findByRole("dialog", {
      name: "Choose an Incus image",
    })
    await userEvent.click(
      await within(reopened).findByRole("button", {
        name: /Debian bookworm/,
      }),
    )
    expect(
      screen.queryByRole("dialog", { name: "Choose an Incus image" }),
    ).not.toBeInTheDocument()
    expect(within(sheet).getByText("Debian bookworm")).toBeInTheDocument()
    expect(within(sheet).getByLabelText("Name")).toHaveValue("debian/12")
    expect(within(sheet).getByLabelText("Distribution")).toHaveValue("Debian")
    expect(within(sheet).getByLabelText("Release")).toHaveValue("bookworm")
    expect(within(sheet).getByLabelText("Variant")).toHaveValue("default")
    expect(within(sheet).getByLabelText("Architecture")).toHaveValue("x86_64")
    expect(within(sheet).getByLabelText("Format")).toHaveValue("qcow2")
    expect(within(sheet).getByLabelText("Kind")).toHaveTextContent("VM")
    expect(within(sheet).getByLabelText("Source")).toHaveValue("debian/12")
    expect(within(sheet).getByLabelText("Download behavior")).toHaveTextContent(
      "Pull dynamically",
    )

    await userEvent.clear(within(sheet).getByLabelText("Variant"))
    await userEvent.type(within(sheet).getByLabelText("Variant"), "cloud")
    await userEvent.click(within(sheet).getByRole("button", { name: "Add" }))

    await waitFor(() => {
      expect(body.name).toBe("debian/12")
    })
    expect(body).toEqual({
      name: "debian/12",
      distribution: "Debian",
      version: "bookworm",
      variant: "cloud",
      architecture: "x86_64",
      format: "qcow2",
      kind: "vm",
      source: "debian/12",
      source_kind: "incus",
      download_mode: "dynamic",
      media_group: null,
    })
  })

  it("downloads an Incus local template to all nodes when chosen", async () => {
    const onlineNode = {
      ...node,
      id: "6a1c1f1e-0000-4000-8000-0000000000a2",
      name: "online-node",
      status: "online",
    }
    const debian = {
      alias: "debian/12",
      distribution: "Debian",
      release: "bookworm",
      variant: "default",
      architecture: "amd64",
      vm: true,
      container: true,
    }

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([])))
    panel.on("GET /api/v1/nodes/placement", () => json(page([onlineNode])))
    panel.on(`GET /api/v1/nodes/${onlineNode.id}/os-images`, () =>
      json(page([debian])),
    )
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/templates", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json(
        {
          id: "t5",
          name: "debian/12",
          description: "",
          distribution: "Debian",
          version: "bookworm",
          variant: "default",
          alias: "debian/12",
          architecture: "x86_64",
          format: "qcow2",
          kind: "vm",
          status: "pending",
          enabled: true,
          available: false,
          media_group: null,
          download_mode: "all_nodes",
        },
        201,
      )
    })

    renderApp("/admin/servers/operating-systems")

    await screen.findByRole("heading", { name: "Operating Systems" })
    await userEvent.click(
      screen.getByRole("button", { name: "Add local template" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Incus Image" }),
    )
    const picker = await screen.findByRole("dialog", {
      name: "Choose an Incus image",
    })
    await waitFor(() => {
      expect(
        within(picker).getByRole("combobox", { name: "Node" }),
      ).toHaveTextContent("online-node")
    })
    await userEvent.click(
      await within(picker).findByRole("button", { name: /Debian bookworm/ }),
    )
    await userEvent.click(within(sheet).getByLabelText("Download behavior"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Download to all nodes" }),
    )
    await userEvent.click(within(sheet).getByRole("button", { name: "Add" }))

    await waitFor(() => {
      expect(body.name).toBe("debian/12")
    })
    expect(body).toMatchObject({
      source_kind: "incus",
      download_mode: "all_nodes",
    })
  })

  it("shows an unavailable catalog error in the Incus image popup", async () => {
    const onlineNode = {
      ...node,
      id: "6a1c1f1e-0000-4000-8000-0000000000a2",
      name: "online-node",
      status: "online",
    }

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/media-groups", () => json(page([])))
    panel.on("GET /api/v1/nodes/placement", () => json(page([onlineNode])))
    panel.on(`GET /api/v1/nodes/${onlineNode.id}/os-images`, () =>
      problem(503, "Node agent is unreachable"),
    )

    renderApp("/admin/servers/operating-systems")

    await screen.findByRole("heading", { name: "Operating Systems" })
    await userEvent.click(
      screen.getByRole("button", { name: "Add local template" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Incus Image" }),
    )
    const picker = await screen.findByRole("dialog", {
      name: "Choose an Incus image",
    })
    expect(await within(picker).findByRole("alert")).toHaveTextContent(
      "Node agent is unreachable",
    )
    expect(
      within(picker).getByRole("heading", { name: "Choose an Incus image" }),
    ).toBeInTheDocument()
    await userEvent.click(within(picker).getByRole("button", { name: "Close" }))
    expect(
      await screen.findByRole("heading", { name: "Add local template" }),
    ).toBeInTheDocument()
  })
})

describe("the admin eggs screen", () => {
  it("imports a Pelican egg document and sets a GitHub catalog repository", async () => {
    let currentSource = "https://example.com/default/index.json"
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/eggs", () => json(page([])))
    panel.on("GET /api/v1/egg-catalog", () => json(page([])))
    panel.on("GET /api/v1/egg-catalog/source", () =>
      json({ url: currentSource }),
    )
    let imported: Record<string, unknown> = {}
    panel.on("POST /api/v1/eggs/import", async (request) => {
      imported = (await request.json()) as Record<string, unknown>

      return json({ id: "egg-1", name: "Paper" }, 201)
    })
    let saved: Record<string, unknown> = {}
    panel.on("PUT /api/v1/egg-catalog/source", async (request) => {
      saved = (await request.json()) as Record<string, unknown>
      currentSource = String(saved.url)

      return json({ url: currentSource })
    })

    renderApp("/admin/eggs")

    await userEvent.click(
      await screen.findByRole("button", { name: "Import egg" }),
    )
    const importSheet = await screen.findByRole("dialog")
    const pelican = {
      meta: { version: "PLCN_v2" },
      name: "Paper",
      docker_images: { "Java 21": "ghcr.io/pelican-eggs/yolks:java_21" },
      startup: "java -jar {{SERVER_JARFILE}}",
      variables: [],
    }
    await userEvent.click(within(importSheet).getByLabelText("Egg document"))
    await userEvent.paste(JSON.stringify(pelican))
    await userEvent.click(
      within(importSheet).getByRole("button", { name: "Import egg" }),
    )

    await waitFor(() => {
      expect((imported.meta as { version?: string } | undefined)?.version).toBe(
        "PLCN_v2",
      )
    })

    await userEvent.click(
      screen.getByRole("button", { name: "Set repository" }),
    )
    const repositorySheet = await screen.findByRole("dialog")
    const urlField = within(repositorySheet).getByLabelText("Repository URL")
    await userEvent.clear(urlField)
    await userEvent.type(urlField, "https://github.com/pelican-eggs/generic")
    await userEvent.click(
      within(repositorySheet).getByRole("button", { name: "Save repository" }),
    )

    await waitFor(() => {
      expect(saved.url).toBe("https://github.com/pelican-eggs/generic")
    })
    expect(
      await screen.findByText(/https:\/\/github\.com\/pelican-eggs\/generic/),
    ).toBeInTheDocument()
  })
})

describe("the admin servers screen", () => {
  it("lists every server with its owner and state", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/admin/servers", () => json(page([server])))

    renderApp("/admin/servers/vms")

    expect(
      await screen.findByRole("heading", { name: "VMs" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("alpha")).toBeInTheDocument()
    expect(screen.getByText("running")).toBeInTheDocument()
  })

  it("removes or force deletes a VM from the row menu", async () => {
    const operator = {
      ...plain,
      permissions: ["server list", "server delete"],
    } satisfies UserView
    const deletions: URL[] = []

    panel.on("GET /api/v1/users/me", () => json(operator))
    panel.on("GET /api/v1/admin/servers", () => json(page([server])))
    panel.on(`DELETE /api/v1/servers/${server.id}`, (request) => {
      const url = new URL(request.url)
      deletions.push(url)
      if (url.searchParams.get("force") === "true") {
        return json({ ...server, node_error: "node agent is unreachable" }, 202)
      }

      return json(server, 202)
    })

    renderApp("/admin/servers/vms")

    expect(await screen.findByText("alpha")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for alpha" }),
    )
    expect(screen.getByRole("menuitem", { name: "Remove" })).toBeInTheDocument()
    expect(
      screen.getByRole("menuitem", { name: "Force delete" }),
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole("menuitem", { name: "Remove" }))
    const removeDialog = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(removeDialog).getByRole("button", { name: "Remove" }),
    )
    await waitFor(() => {
      expect(deletions).toHaveLength(1)
    })
    expect(deletions[0]?.searchParams.has("force")).toBe(false)

    await waitFor(() => {
      expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument()
    })
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for alpha" }),
    )
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Force delete" }),
    )
    const forceDialog = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(forceDialog).getByRole("button", { name: "Force delete" }),
    )
    await waitFor(() => {
      expect(deletions).toHaveLength(2)
    })
    expect(deletions[1]?.searchParams.get("force")).toBe("true")
    expect(
      await screen.findByText(/node agent is unreachable/),
    ).toBeInTheDocument()
  })

  it("hides row actions without the server delete permission", async () => {
    const viewer = {
      ...plain,
      permissions: ["server list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(viewer))
    panel.on("GET /api/v1/admin/servers", () => json(page([server])))

    renderApp("/admin/servers/vms")

    expect(await screen.findByText("alpha")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Actions for alpha" }),
    ).not.toBeInTheDocument()
  })

  it("shows inert placeholders for containers and Docker images", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    const containers = renderApp("/admin/servers/containers")
    expect(
      await screen.findByRole("heading", { name: "Containers" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    containers.unmount()

    renderApp("/admin/servers/images")
    expect(
      await screen.findByRole("heading", { name: "Docker Images" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
  })
})

describe("the admin general settings screen", () => {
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

  it("renders branding and display settings under one save without LDAP or operations", async () => {
    mockPanelSettingsReads()
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings/branding", () => json(settings))

    renderApp("/admin/settings")

    expect(
      await screen.findByRole("heading", { name: "Panel Settings" }),
    ).toBeInTheDocument()
    expect(await screen.findByLabelText("Site name")).toHaveValue("Leaf")
    expect(screen.queryByRole("tab")).not.toBeInTheDocument()
    for (const heading of [
      "Branding",
      "Appearance",
      "Display and navigation",
    ]) {
      expect(screen.getByRole("heading", { name: heading })).toBeInTheDocument()
    }
    expect(
      screen.getByRole("button", { name: "Save panel settings" }),
    ).toBeInTheDocument()
    for (const label of [
      "Display units",
      "Display width",
      "Navigation layout",
      "Default language",
    ]) {
      expect(screen.getByText(label)).toBeInTheDocument()
    }
    for (const moved of [
      "LDAP authentication",
      "LDAP directory",
      "Operations",
      "Maintenance",
      "Activity retention",
      "Dashboard update entry",
      "Login throttling",
      "API credentials",
      "Search",
      "Backup throttling",
      "Rate limits",
      "Captcha",
    ]) {
      expect(
        screen.queryByRole("heading", { name: moved }),
        moved,
      ).not.toBeInTheDocument()
    }
    for (const movedText of [
      "LDAP authentication",
      "LDAP directory",
      "Operations",
      "Maintenance",
      "Activity retention",
      "Dashboard update entry",
      "Login throttling",
      "API credentials",
      "Backup throttling",
      "Rate limits",
      "Captcha",
    ]) {
      expect(screen.queryByText(movedText), movedText).not.toBeInTheDocument()
    }
    for (const removed of [
      "Authentication providers",
      "Support access",
      "Hostname",
      "Panel information",
      "TLS certificate",
      "Database tools",
      "License",
      "Cloud setup",
      "Hooks",
      "Webhook retention",
    ]) {
      expect(
        screen.queryByRole("heading", { name: removed }),
        removed,
      ).not.toBeInTheDocument()
      expect(screen.queryByText(removed), removed).not.toBeInTheDocument()
    }
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) => new URL(call.url).pathname === "/api/v1/settings",
        ),
      ).toBe(true)
    })
    expect(
      panel.calls.some((call) =>
        [
          "/api/v1/api-credentials",
          "/api/v1/security/throttle",
          "/api/v1/security/ldap",
          "/api/v1/panel/operations",
          "/api/v1/panel/update/status",
        ].includes(new URL(call.url).pathname),
      ),
    ).toBe(false)
  })

  it("saves branding colors and display settings together with one save", async () => {
    let updateBody: Record<string, unknown> | undefined
    let settingsBody: Record<string, unknown> | undefined

    mockPanelSettingsReads()
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings/branding", () => json(settings))
    panel.on("PATCH /api/v1/settings/branding", async (request) => {
      updateBody = (await request.json()) as Record<string, unknown>

      return json({ ...settings, ...updateBody })
    })
    panel.on("PUT /api/v1/settings", async (request) => {
      settingsBody = (await request.json()) as Record<string, unknown>

      return json({ ...runtimeSettings, ...settingsBody })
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
      screen.getByRole("button", { name: "Save panel settings" }),
    )

    await waitFor(() => {
      expect(updateBody).toBeDefined()
      expect(settingsBody).toBeDefined()
    })
    expect(updateBody).toMatchObject({
      primary_color: "#ff0000",
    })
    expect(settingsBody).toMatchObject({
      display_units: "binary",
      display_width: "normal",
      navigation_layout: "side",
      default_language: "en-US",
    })
  })
})

describe("the admin limits and security screen", () => {
  it("groups container limits, login security, activity, and maintenance", async () => {
    let settingsBody: Record<string, unknown> | undefined
    let throttleBody: Record<string, unknown> | undefined
    let maintenanceBody: Record<string, unknown> | undefined
    const limitsSettings = {
      ...runtimeSettings,
      backup: { backup_throttle_limit: 5, backup_throttle_period_minutes: 30 },
      miscellaneous: {
        ...runtimeSettings.miscellaneous,
        captcha_enabled: false,
        captcha_provider: "none",
      },
      operations: {
        ...runtimeSettings.operations,
        activity_retention_days: 30,
        activity_hide_admin: false,
        webhook_timeout_seconds: 10,
        rate_limits: { "file-pull": { limit: 10, period_seconds: 60 } },
      },
    } satisfies PanelSettingsResponse

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings", () => json(limitsSettings))
    panel.on("GET /api/v1/security/throttle", () =>
      json({ max_attempts: 5, ban_seconds: 900 }),
    )
    panel.on("GET /api/v1/panel/operations", () =>
      json({
        maintenance: false,
        update_running: false,
        update_entry_enabled: true,
      }),
    )
    panel.on("PUT /api/v1/settings", async (request) => {
      settingsBody = (await request.json()) as Record<string, unknown>

      return json(limitsSettings)
    })
    panel.on("PUT /api/v1/security/throttle", async (request) => {
      throttleBody = (await request.json()) as Record<string, unknown>

      return json({ max_attempts: 7, ban_seconds: 1200 })
    })
    panel.on("PUT /api/v1/panel/maintenance", async (request) => {
      maintenanceBody = (await request.json()) as Record<string, unknown>

      return json({
        maintenance: true,
        update_running: false,
        update_entry_enabled: true,
      })
    })

    renderApp("/admin/settings/limits")

    expect(
      await screen.findByRole("heading", { name: "Limits & Security" }),
    ).toBeInTheDocument()
    const limit = await screen.findByLabelText("File pull limit")
    for (const heading of [
      "Container limits",
      "Login security",
      "Activity",
      "Maintenance",
      "Notifications",
    ]) {
      expect(screen.getByRole("heading", { name: heading })).toBeInTheDocument()
    }
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    expect(
      document.querySelectorAll('[data-slot="settings-group"]'),
    ).toHaveLength(5)
    expect(screen.queryByLabelText("Webhook timeout")).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /update/i }),
    ).not.toBeInTheDocument()
    await userEvent.clear(limit)
    await userEvent.type(limit, "3")
    const attempts = screen.getByLabelText("Max login attempts")
    await userEvent.clear(attempts)
    await userEvent.type(attempts, "7")
    const ban = screen.getByLabelText("Login ban seconds")
    await userEvent.clear(ban)
    await userEvent.type(ban, "1200")
    await userEvent.click(screen.getByLabelText("Maintenance mode"))
    await userEvent.click(screen.getByRole("button", { name: "Save limits" }))

    await waitFor(() => {
      expect(settingsBody).toBeDefined()
      expect(throttleBody).toBeDefined()
      expect(maintenanceBody).toBeDefined()
    })
    expect(settingsBody).toMatchObject({
      backup_throttle_limit: 5,
      backup_throttle_period_minutes: 30,
      captcha_enabled: false,
      captcha_provider: "none",
      transfer_batch_timeout_minutes: 60,
      activity_hide_admin: false,
      rate_limits: { "file-pull": { limit: 3, period_seconds: 60 } },
    })
    expect(settingsBody).not.toHaveProperty("webhook_timeout_seconds")
    expect(settingsBody).not.toHaveProperty("dashboard_update_entry")
    expect(throttleBody).toEqual({ max_attempts: 7, ban_seconds: 1200 })
    expect(maintenanceBody).toEqual({ enabled: true })
    expect(
      panel.calls.some((call) => call.url.includes("/api/v1/webhooks")),
    ).toBe(false)
    expect(
      panel.calls.some((call) =>
        new URL(call.url).pathname.startsWith("/api/v1/panel/update"),
      ),
    ).toBe(false)
  })
})

describe("the admin API credentials screen", () => {
  it("shows an inert placeholder without API requests or an endpoints table", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    renderApp("/admin/settings/api-credentials")

    expect(
      await screen.findByRole("heading", { name: "API Credentials" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("To be constructed")).toBeInTheDocument()
    expect(
      document.querySelector('[data-slot="table-placeholder"]'),
    ).not.toBeNull()
    expect(
      screen.queryByRole("heading", { name: "API endpoints" }),
    ).not.toBeInTheDocument()
    expect(screen.queryByText("API endpoints")).not.toBeInTheDocument()
    expect(screen.queryByText("leaf_abc")).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", {
        name: /add credential|edit memo|revoke/i,
      }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) =>
        ["/api/v1/api-credentials", "/api/v1/openapi.json"].includes(
          new URL(call.url).pathname,
        ),
      ),
    ).toBe(false)
  })
})

describe("the admin container settings screen", () => {
  it("saves allocation, database, and server behavior settings", async () => {
    let body: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings", () => json(runtimeSettings))
    panel.on("PUT /api/v1/settings", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json(runtimeSettings)
    })

    renderApp("/admin/settings/containers")

    expect(
      await screen.findByRole("heading", { name: "Container Settings" }),
    ).toBeInTheDocument()
    expect(screen.queryByText("To be constructed")).not.toBeInTheDocument()

    await userEvent.click(
      await screen.findByLabelText("Allocation creation enabled"),
    )
    expect(screen.queryByText("Random database host")).not.toBeInTheDocument()
    expect(
      screen.queryByLabelText("Random database host enabled"),
    ).not.toBeInTheDocument()
    const start = screen.getByLabelText("First port")
    await userEvent.clear(start)
    await userEvent.type(start, "21000")
    const fileEditLimit = screen.getByLabelText("File edit limit (MB)")
    expect(fileEditLimit).toHaveValue(1)
    await userEvent.clear(fileEditLimit)
    await userEvent.type(fileEditLimit, "2")
    await userEvent.click(
      screen.getByRole("button", { name: "Save container settings" }),
    )

    await waitFor(() => {
      expect(body).toBeDefined()
    })
    expect(body).toMatchObject({
      client_allocations_enabled: true,
      client_databases_enabled: true,
      allocation_creation_enabled: true,
      allocation_port_range: { start: 21000, end: 30000 },
      editable_server_descriptions: true,
      file_edit_limit_bytes: 2097152,
    })
    expect(body).not.toHaveProperty("client_databases_allow_random")
  })
})

describe("the admin authentication screen", () => {
  it("manages panel-wide social providers, LDAP, and excludes organization SSO providers", async () => {
    const github = {
      id: "6a1c1f1e-0000-4000-8000-0000000000f1",
      provider_id: "github",
      kind: "social",
      issuer: "https://github.com/login/oauth",
      client_id: "client",
      callback_url: "https://panel.example.com/callback",
      scopes: ["read:user"],
      enabled: true,
      organization_id: null,
    } satisfies ProviderView
    const organizationProvider = {
      ...github,
      id: "6a1c1f1e-0000-4000-8000-0000000000f2",
      provider_id: "acme-sso",
      kind: "organization",
      organization_id: "6a1c1f1e-0000-4000-8000-0000000000d1",
    } satisfies ProviderView

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/sso/providers", (request) => {
      const panelOnly =
        new URL(request.url).searchParams.get("panel") === "true"

      return json(page(panelOnly ? [github] : [github, organizationProvider]))
    })
    panel.on("GET /api/v1/security/ldap", () => json(null))

    renderApp("/admin/settings/authentication")

    expect(
      await screen.findByRole("heading", { name: "Authentication" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("github")).toBeInTheDocument()
    expect(screen.queryByText("acme-sso")).not.toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Add provider" }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole("heading", { name: "LDAP directory" }),
    ).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) => new URL(call.url).pathname === "/api/v1/security/ldap",
      ),
    ).toBe(true)
    expect(
      screen.getByRole("button", { name: "Save LDAP" }),
    ).toBeInTheDocument()
    expect(screen.getByLabelText("Bind DN")).toBeInTheDocument()
    expect(screen.getByLabelText("Use TLS")).toBeInTheDocument()
  })
})

describe("the admin mail screen", () => {
  it("marks SMTP configuration as to be constructed and keeps notifications and templates configurable", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings", () => json(runtimeSettings))
    panel.on("GET /api/v1/email/templates", () => json(page([])))

    renderApp("/admin/settings/mail")

    expect(
      await screen.findByRole("heading", { name: "Mail" }, { timeout: 30_000 }),
    ).toBeInTheDocument()
    expect(
      await screen.findByText("To be constructed", {}, { timeout: 30_000 }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole(
        "heading",
        { name: "Mail notifications" },
        { timeout: 30_000 },
      ),
    ).toBeInTheDocument()
    expect(
      await screen.findByLabelText("Account created", {}, { timeout: 30_000 }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole(
        "heading",
        { name: "Email templates" },
        { timeout: 30_000 },
      ),
    ).toBeInTheDocument()
    expect(
      panel.calls.some((call) => call.url.includes("/api/v1/email/settings")),
    ).toBe(false)
  })

  it("saves mail notification toggles", async () => {
    let saved: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/settings", () => json(runtimeSettings))
    panel.on("GET /api/v1/email/templates", () => json(page([])))
    panel.on("PUT /api/v1/settings", async (request) => {
      saved = (await request.json()) as Record<string, unknown>

      return json(runtimeSettings)
    })

    renderApp("/admin/settings/mail")

    await userEvent.click(
      await screen.findByLabelText("Account created", {}, { timeout: 30_000 }),
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Save mail notifications" }),
    )

    await waitFor(() => {
      expect(saved).toEqual({
        mail_notifications: {
          enabled: true,
          account_created: false,
          subuser_added: true,
          subuser_removed: true,
          install_completed: true,
          reinstall_completed: true,
          backup_completed: true,
          restore_completed: true,
          restore_failed: true,
        },
      })
    })
  })
})

describe("the admin virtualization settings screen", () => {
  it("stacks recipes and clustering without tabs, plans, or VirtAI", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockVirtualizationReads()

    renderApp("/admin/settings/virtualization")

    expect(
      await screen.findByRole("heading", { name: "Virtualization Settings" }),
    ).toBeInTheDocument()
    expect(screen.queryByRole("tab")).not.toBeInTheDocument()
    for (const heading of [
      "Recipes",
      "Node groups",
      "Server groups",
      "Import sources",
      "Baremetal",
      "Load balancers",
      "Passthrough devices",
    ]) {
      expect(screen.getByRole("heading", { name: heading })).toBeInTheDocument()
    }
    for (const removed of ["VPS plans", "User plans", "VirtAI"]) {
      expect(
        screen.queryByRole("heading", { name: removed }),
      ).not.toBeInTheDocument()
    }
    expect(
      panel.calls.some((call) => {
        const path = new URL(call.url).pathname
        return path.startsWith("/api/v1/plans") || path.includes("/virtai")
      }),
    ).toBe(false)
  })
})

describe("the admin platform notices", () => {
  it("creates a notice addressed to selected users", async () => {
    let createdBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))
    mockPanelSettingsReads()
    panel.on("POST /api/v1/notices", async (request) => {
      createdBody = (await request.json()) as Record<string, unknown>

      return json(
        {
          id: "notice-1",
          title: "Heads up",
          body: "Read me",
          active: true,
          audience: "users",
          users: [plain.id],
        },
        201,
      )
    })

    renderApp("/admin/settings")

    await screen.findByRole(
      "heading",
      { name: "Panel Settings" },
      { timeout: 30_000 },
    )
    await userEvent.click(screen.getByRole("button", { name: "Add notice" }))
    const dialog = await screen.findByRole("dialog")
    await userEvent.type(within(dialog).getByLabelText("Title"), "Heads up")
    await userEvent.type(within(dialog).getByLabelText("Body"), "Read me")
    await userEvent.click(within(dialog).getByLabelText("Audience"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Selected users" }),
    )
    await userEvent.click(
      await within(dialog).findByLabelText("user@example.com"),
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Create notice" }),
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
    mockPanelSettingsReads()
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

    renderApp("/admin/settings")

    await screen.findByRole(
      "heading",
      { name: "Panel Settings" },
      { timeout: 30_000 },
    )
    await screen.findByText("Heads up")
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Heads up" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }))
    const dialog = await screen.findByRole("dialog")
    const title = within(dialog).getByLabelText("Title")
    expect(title).toHaveValue("Heads up")
    await userEvent.clear(title)
    await userEvent.type(title, "Updated")
    const body = within(dialog).getByLabelText("Body")
    await userEvent.clear(body)
    await userEvent.type(body, "New body")
    await userEvent.click(within(dialog).getByLabelText("Audience"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Selected users" }),
    )
    await userEvent.click(
      await within(dialog).findByLabelText("user@example.com"),
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Save notice" }),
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

/// The reads the unified Audit Logs screen makes for a root administrator.
function mockActivityLogsReads() {
  panel.on("GET /api/v1/tasks", () => json(page([])))
  panel.on("GET /api/v1/alerts", () => json(page([])))
  panel.on("GET /api/v1/panel/logs", () => json(page([])))
  panel.on("GET /api/v1/logs", () =>
    json({ data: [], meta: { next_cursor: null } }),
  )
}

describe("the admin audit logs screen", () => {
  it("lists entries, exposes its navigation link, and filters on the server", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockActivityLogsReads()
    panel.on("GET /api/v1/logs", (request) => {
      const category = new URL(request.url).searchParams.get("category")

      return json({
        data: category === "security" ? [securityEntry] : [auditEntry],
        meta: { next_cursor: null },
      })
    })

    renderApp("/admin/audit-logs")

    expect(
      await screen.findByRole("heading", { name: "Audit Logs", level: 1 }),
    ).toBeInTheDocument()
    const nav = await screen.findByRole("navigation", {
      name: "Administration",
    })
    expect(
      within(nav).getByRole("link", { name: "Audit Logs" }),
    ).toHaveAttribute("href", "/admin/audit-logs")
    const auditHeading = await screen.findByRole("heading", {
      name: "Audit Logs",
      level: 2,
    })
    const auditCard = auditHeading.closest('[data-slot="card"]')
    expect(auditCard).not.toBeNull()
    expect(await screen.findByText("server.updated")).toBeInTheDocument()

    await userEvent.click(
      within(auditCard as HTMLElement).getByRole("button", {
        name: "Advanced search",
      }),
    )
    const filters = await screen.findByRole("dialog")
    await userEvent.type(
      within(filters).getByRole("textbox", { name: "Value 1" }),
      "security",
    )
    await userEvent.click(
      within(filters).getByRole("button", { name: "Apply filters" }),
    )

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

  it("pages the audit feed with the table pagination controls", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockActivityLogsReads()
    panel.on("GET /api/v1/logs", (request) => {
      const page = new URL(request.url).searchParams.get("page")

      if (page === "2") {
        return json({
          data: [securityEntry],
          meta: { next_cursor: null, total: 100 },
        })
      }

      return json({
        data: [auditEntry],
        meta: { next_cursor: null, total: 100 },
      })
    })

    renderApp("/admin/activity-logs")

    expect(await screen.findByText("server.updated")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Go to next page" }),
    )

    expect(await screen.findByText("security.login.failed")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) => new URL(call.url).searchParams.get("page") === "2",
      ),
    ).toBe(true)
  })

  it("shows the entry detail with actor, subjects, changes, and outcome", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockActivityLogsReads()
    panel.on("GET /api/v1/logs", () =>
      json({ data: [auditEntry], meta: { next_cursor: null } }),
    )
    panel.on(`GET /api/v1/logs/${auditEntry.id}`, () => json(auditEntry))

    renderApp("/admin/audit-logs")

    expect(await screen.findByText("server.updated")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for server.updated" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Details" }))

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
    mockActivityLogsReads()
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
      within(nav).queryByRole("button", { name: "Monitoring" }),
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
    panel.on("GET /api/v1/notices", () => json(page([])))

    renderApp("/admin/audit-logs")

    expect(
      await screen.findByRole("heading", { name: "Administration" }),
    ).toBeInTheDocument()
    expect(panel.calls.some((call) => call.url.includes("/api/v1/logs"))).toBe(
      false,
    )
  })
})

describe("the admin activity logs operations section", () => {
  it("shows tasks and alerts without prune controls", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    mockActivityLogsReads()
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
      await screen.findByRole("heading", { name: "Audit Logs", level: 1 }),
    ).toBeInTheDocument()
    expect(await screen.findByText("provision")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname === "/api/v1/tasks" &&
          new URL(call.url).searchParams.get("active") === "true",
      ),
    ).toBe(true)
    expect(await screen.findByText("High load")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /prune/i }),
    ).not.toBeInTheDocument()
    expect(screen.queryByText("Prune before")).not.toBeInTheDocument()
  })
})

describe("the admin placeholders", () => {
  it("renders inert placeholders for Monitoring and Billing", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    const monitoring = renderApp("/admin/monitoring")
    expect(
      await screen.findByRole("heading", { name: "Monitoring" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    monitoring.unmount()

    renderApp("/admin/billing/invoices")
    expect(
      await screen.findByRole("heading", { name: "Invoices" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
  })

  it("renders the Firewalls placeholder over a blurred inert table", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    renderApp("/admin/firewall")

    expect(
      await screen.findByRole("heading", { name: "Firewalls" }),
    ).toBeInTheDocument()
    const blurred = document.querySelector('[data-slot="table-placeholder"]')
    expect(blurred).not.toBeNull()
    expect(blurred?.querySelector("table")).not.toBeNull()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Firewall plans" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Add plan" }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) =>
        new URL(call.url).pathname.startsWith("/api/v1/firewall/plans"),
      ),
    ).toBe(false)
  })
})

describe("the admin storage screen", () => {
  const pool = {
    id: "pool-1",
    name: "fast-pool",
    kind: "file",
    path: "/var/lib/leaf/pools/fast",
    nodes: [],
    used_bytes: 1024,
    total_bytes: 4096,
  }
  const storageServer = {
    id: "storage-server-1",
    name: "nas-01",
    kind: "nfs",
    address: "10.0.0.10",
    nodes: [],
    has_credentials: true,
  }
  const volume = {
    id: "volume-1",
    name: "data-disk",
    pool_id: "pool-1",
    size_gb: 20,
    format: "raw",
    server_id: null,
  }
  const orphan = {
    id: "orphan-1",
    name: "stale-disk",
    node_id: "node-1",
    pool_id: "pool-1",
    size_gb: 5,
    format: "qcow2",
  }

  function mockStorageReads() {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/storage/pools", () => json(page([pool])))
    panel.on("GET /api/v1/storage/servers", () => json(page([storageServer])))
    panel.on("GET /api/v1/volumes", () => json(page([volume])))
    panel.on("GET /api/v1/storage/orphans", () => json(page([orphan])))
    panel.on("GET /api/v1/mounts", () => json(page([])))
  }

  it("lists pools, storage servers, volumes, and orphaned disks in one table", async () => {
    mockStorageReads()

    renderApp("/admin/storage")

    expect(
      await screen.findByRole("heading", { name: "Storage" }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole("heading", { name: "Storages" }),
    ).toBeInTheDocument()
    for (const title of [
      "Storage pools",
      "Storage servers",
      "Volumes",
      "Orphaned disks",
    ]) {
      expect(
        screen.queryByRole("heading", { name: title }),
      ).not.toBeInTheDocument()
    }
    expect(await screen.findByText("fast-pool")).toBeInTheDocument()
    expect(screen.getByText("nas-01")).toBeInTheDocument()
    expect(screen.getByText("data-disk")).toBeInTheDocument()
    expect(screen.getByText("stale-disk")).toBeInTheDocument()
    expect(screen.getByText("Pool")).toBeInTheDocument()
    expect(screen.getByText("Storage server")).toBeInTheDocument()
    expect(screen.getByText("Volume")).toBeInTheDocument()
    expect(screen.getByText("Orphaned disk")).toBeInTheDocument()
  })

  it("runs row actions by row type", async () => {
    mockStorageReads()
    panel.on(
      "DELETE /api/v1/storage/pools/pool-1",
      () => new Response(null, { status: 204 }),
    )
    panel.on(
      "DELETE /api/v1/storage/orphans/orphan-1",
      () => new Response(null, { status: 204 }),
    )

    renderApp("/admin/storage")

    await screen.findByText("fast-pool")
    expect(
      await screen.findByRole("heading", { name: "Storages" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Actions for nas-01" }),
    ).not.toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for fast-pool" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))
    const poolConfirm = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(poolConfirm).getByRole("button", { name: "Delete" }),
    )
    expect(
      panel.calls.some(
        (call) =>
          call.method === "DELETE" &&
          call.url.endsWith("/api/v1/storage/pools/pool-1"),
      ),
    ).toBe(true)

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for stale-disk" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Remove" }))
    const orphanConfirm = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(orphanConfirm).getByRole("button", { name: "Remove" }),
    )
    expect(
      panel.calls.some(
        (call) =>
          call.method === "DELETE" &&
          new URL(call.url).pathname === "/api/v1/storage/orphans/orphan-1",
      ),
    ).toBe(true)
  })

  it("requests and offers only the resource kinds the caller may read", async () => {
    const volumeOnly = {
      ...plain,
      permissions: ["volume list"],
    } satisfies UserView
    panel.on("GET /api/v1/users/me", () => json(volumeOnly))
    panel.on("GET /api/v1/volumes", () => json(page([volume])))

    renderApp("/admin/storage")

    expect(await screen.findByText("data-disk")).toBeInTheDocument()
    expect(
      await screen.findByRole("heading", { name: "Storages" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Add volume" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Add pool" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Add storage server" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Mounts" }),
    ).not.toBeInTheDocument()
    for (const path of [
      "/api/v1/storage/pools",
      "/api/v1/storage/servers",
      "/api/v1/storage/orphans",
      "/api/v1/mounts",
    ]) {
      expect(
        panel.calls.some((call) => new URL(call.url).pathname === path),
      ).toBe(false)
    }
  })

  it("renders only mounts for a mount-only administrator", async () => {
    const mountOnly = {
      ...plain,
      permissions: ["mount list"],
    } satisfies UserView
    panel.on("GET /api/v1/users/me", () => json(mountOnly))
    panel.on("GET /api/v1/mounts", () => json(page([])))

    renderApp("/admin/storage")

    expect(
      await screen.findByRole("heading", { name: "Mounts" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Storages" }),
    ).not.toBeInTheDocument()
    for (const path of [
      "/api/v1/storage/pools",
      "/api/v1/storage/servers",
      "/api/v1/storage/orphans",
      "/api/v1/volumes",
    ]) {
      expect(
        panel.calls.some((call) => new URL(call.url).pathname === path),
      ).toBe(false)
    }
  })
})

describe("the admin network screen", () => {
  const pool = {
    id: "pool-1",
    name: "public",
    cidr: "203.0.113.0/28",
    gateway: "203.0.113.1",
    netmask: "255.255.255.240",
    dns_servers: ["1.1.1.1"],
    nodes: [node.id],
    node_groups: ["group-1"],
    reverse_dns: false,
    address_count: 3,
  } satisfies IpPoolView
  const subnet = {
    id: "subnet-1",
    name: "public-v6",
    cidr: "2001:db8:1::/64",
    gateway: "2001:db8:1::1",
    netmask: "ffff:ffff:ffff:ffff::",
    mode: "address",
    dns_servers: ["2606:4700:4700::1111"],
    nodes: [node.id],
    node_groups: ["group-1"],
    allocated: 1,
    addresses: ["2001:db8:1::2"],
    router_prefixes: [],
  } satisfies Ipv6SubnetView
  const nodeGroup = {
    id: "group-1",
    name: "eu-west",
    nodes: [node.id],
  } satisfies NodeGroupView
  const poolAddresses = [
    {
      id: "address-1",
      address: "203.0.113.2",
      state: "free",
      primary: false,
      server_id: null,
    },
    {
      id: "address-2",
      address: "203.0.113.3",
      state: "assigned",
      primary: true,
      server_id: "server-1",
    },
  ] satisfies PoolIpView[]

  function mockNetworkReads(pools: IpPoolView[] = [pool]) {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/ip-pools", () => json(page(pools)))
    panel.on("GET /api/v1/ipv6-subnets", () => json(page([subnet])))
    panel.on("GET /api/v1/nodes", () => json(page([node])))
    panel.on("GET /api/v1/node-groups", () => json(page([nodeGroup])))
  }

  it("lists IP groups and IPv6 subnets with the shared field set", async () => {
    mockNetworkReads()

    renderApp("/admin/network")

    expect(
      await screen.findByRole("heading", { name: "Network" }),
    ).toBeInTheDocument()
    for (const title of [
      "VPCs",
      "Security groups",
      "DNS servers",
      "DNS plans",
      "Zones",
      "Domain forwarding",
    ]) {
      expect(
        screen.queryByRole("heading", { name: title }),
      ).not.toBeInTheDocument()
    }
    expect(
      screen.queryByRole("columnheader", { name: "Server groups" }),
    ).not.toBeInTheDocument()
    expect((await screen.findAllByText("eu-west")).length).toBeGreaterThan(0)
    expect(screen.getByText("public")).toBeInTheDocument()
    expect(screen.getByText("255.255.255.240")).toBeInTheDocument()
    expect(screen.getAllByText("agent").length).toBeGreaterThan(0)
    expect(screen.getByText("public-v6")).toBeInTheDocument()
    expect(screen.getByText("ffff:ffff:ffff:ffff::")).toBeInTheDocument()
    expect(screen.getByText("2606:4700:4700::1111")).toBeInTheDocument()
    for (const path of [
      "/api/v1/vpcs",
      "/api/v1/security-groups",
      "/api/v1/dns-servers",
      "/api/v1/dns-zones",
      "/api/v1/dns-plans",
      "/api/v1/domain-forwardings",
    ]) {
      expect(
        panel.calls.some((call) => new URL(call.url).pathname === path),
      ).toBe(false)
    }
  })

  it("creates an IP group with combobox selections and staged addresses", async () => {
    let createBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/ip-pools", () => json(page([])))
    panel.on("GET /api/v1/ipv6-subnets", () => json(page([])))
    panel.on("GET /api/v1/nodes", () => json(page([node])))
    panel.on("GET /api/v1/node-groups", () => json(page([nodeGroup])))
    panel.on("POST /api/v1/ip-pools", async (request) => {
      createBody = (await request.json()) as Record<string, unknown>

      return json(pool, 201)
    })

    renderApp("/admin/network")

    await screen.findByRole("heading", { name: "IP Groups" })
    await userEvent.click(screen.getByRole("button", { name: "Add IP group" }))
    const dialog = await screen.findByRole("dialog")
    expect(
      within(dialog).queryByLabelText("Server group IDs (comma-separated)"),
    ).not.toBeInTheDocument()

    await userEvent.type(within(dialog).getByLabelText("Name"), "public")
    await userEvent.type(
      within(dialog).getByLabelText("Network (CIDR)"),
      "203.0.113.0/28",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Gateway"),
      "203.0.113.1",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Nameserver 1"),
      "1.1.1.1",
    )

    const nodesInput = within(dialog).getByLabelText("Nodes")
    await userEvent.click(nodesInput)
    await userEvent.click(await screen.findByRole("option", { name: "agent" }))
    const groupsInput = within(dialog).getByLabelText("Node groups")
    await userEvent.click(groupsInput)
    await userEvent.click(
      await screen.findByRole("option", { name: "eu-west" }),
    )
    await userEvent.click(within(dialog).getByText("Add IP group"))
    expect(within(dialog).getAllByText("agent").length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText("eu-west").length).toBeGreaterThan(0)

    await userEvent.type(
      within(dialog).getByLabelText("First IP"),
      "203.0.113.2",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Last IP"),
      "203.0.113.4",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add range" }),
    )
    for (const address of ["203.0.113.2", "203.0.113.3", "203.0.113.4"]) {
      expect(within(dialog).getByText(address)).toBeInTheDocument()
    }
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove 203.0.113.3" }),
    )
    expect(within(dialog).queryByText("203.0.113.3")).not.toBeInTheDocument()

    await userEvent.type(
      within(dialog).getByLabelText("IP address"),
      "203.0.113.5",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add IP" }),
    )
    expect(within(dialog).getByText("203.0.113.5")).toBeInTheDocument()

    await userEvent.click(
      within(dialog).getByRole("button", { name: "Create IP group" }),
    )

    await waitFor(() => {
      expect(createBody).toBeDefined()
    })
    expect(createBody).toMatchObject({
      name: "public",
      cidr: "203.0.113.0/28",
      gateway: "203.0.113.1",
      dns_servers: ["1.1.1.1"],
      nodes: [node.id],
      node_groups: ["group-1"],
      addresses: ["203.0.113.2", "203.0.113.4", "203.0.113.5"],
    })
    expect(createBody).not.toHaveProperty("server_groups")
  })

  it("edits an IP group and manages its live addresses", async () => {
    let updateBody: Record<string, unknown> | undefined
    let rangeBody: Record<string, unknown> | undefined
    let addressBody: Record<string, unknown> | undefined

    mockNetworkReads()
    panel.on("GET /api/v1/ip-pools/pool-1/addresses", () =>
      json(page(poolAddresses)),
    )
    panel.on("PUT /api/v1/ip-pools/pool-1", async (request) => {
      updateBody = (await request.json()) as Record<string, unknown>

      return json(pool)
    })
    panel.on("DELETE /api/v1/ip-pools/pool-1/addresses/address-1", () =>
      json(pool),
    )
    panel.on(
      "POST /api/v1/ip-pools/pool-1/addresses/range",
      async (request) => {
        rangeBody = (await request.json()) as Record<string, unknown>

        return json(pool)
      },
    )
    panel.on("POST /api/v1/ip-pools/pool-1/addresses", async (request) => {
      addressBody = (await request.json()) as Record<string, unknown>

      return json(pool)
    })

    renderApp("/admin/network")

    await screen.findByText("public")
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for public" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }))
    const dialog = await screen.findByRole("dialog")
    expect(await within(dialog).findByText("203.0.113.2")).toBeInTheDocument()
    expect(within(dialog).getByText("assigned")).toBeInTheDocument()
    expect(
      within(dialog).getByRole("button", { name: "Remove 203.0.113.2" }),
    ).toBeInTheDocument()
    expect(
      within(dialog).queryByRole("button", { name: "Remove 203.0.113.3" }),
    ).not.toBeInTheDocument()

    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove 203.0.113.2" }),
    )
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname ===
              "/api/v1/ip-pools/pool-1/addresses/address-1",
        ),
      ).toBe(true)
    })

    await userEvent.type(
      within(dialog).getByLabelText("First IP"),
      "203.0.113.6",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Last IP"),
      "203.0.113.7",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add range" }),
    )
    await waitFor(() => {
      expect(rangeBody).toEqual({ first: "203.0.113.6", last: "203.0.113.7" })
    })

    await userEvent.type(
      within(dialog).getByLabelText("IP address"),
      "203.0.113.8",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add IP" }),
    )
    await waitFor(() => {
      expect(addressBody).toEqual({ address: "203.0.113.8" })
    })

    const nameInput = within(dialog).getByLabelText("Name")
    await userEvent.clear(nameInput)
    await userEvent.type(nameInput, "renamed")
    await userEvent.click(within(dialog).getByRole("button", { name: "Save" }))
    await waitFor(() => {
      expect(updateBody).toBeDefined()
    })
    expect(updateBody).toEqual({
      name: "renamed",
      dns_servers: ["1.1.1.1"],
      nodes: [node.id],
      node_groups: ["group-1"],
    })
  })

  it("creates an IPv6 subnet with nameservers and combobox scope", async () => {
    let createBody: Record<string, unknown> | undefined

    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/ip-pools", () => json(page([])))
    panel.on("GET /api/v1/ipv6-subnets", () => json(page([])))
    panel.on("GET /api/v1/nodes", () => json(page([node])))
    panel.on("GET /api/v1/node-groups", () => json(page([nodeGroup])))
    panel.on("POST /api/v1/ipv6-subnets", async (request) => {
      createBody = (await request.json()) as Record<string, unknown>

      return json(subnet, 201)
    })

    renderApp("/admin/network")

    await screen.findByRole("heading", { name: "IPv6 subnets" })
    await userEvent.click(
      screen.getByRole("button", { name: "Add IPv6 subnet" }),
    )
    const dialog = await screen.findByRole("dialog")
    await userEvent.type(within(dialog).getByLabelText("Name"), "public-v6")
    await userEvent.type(
      within(dialog).getByLabelText("Network (CIDR)"),
      "2001:db8:1::/64",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Gateway"),
      "2001:db8:1::1",
    )
    await userEvent.type(
      within(dialog).getByLabelText("Nameserver 1"),
      "2606:4700:4700::1111",
    )
    await userEvent.click(within(dialog).getByLabelText("Nodes"))
    await userEvent.click(await screen.findByRole("option", { name: "agent" }))
    await userEvent.click(within(dialog).getByLabelText("Node groups"))
    await userEvent.click(
      await screen.findByRole("option", { name: "eu-west" }),
    )
    await userEvent.click(within(dialog).getByText("Add IPv6 subnet"))
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Create IPv6 subnet" }),
    )

    await waitFor(() => {
      expect(createBody).toBeDefined()
    })
    expect(createBody).toEqual({
      name: "public-v6",
      cidr: "2001:db8:1::/64",
      gateway: "2001:db8:1::1",
      mode: "address",
      dns_servers: ["2606:4700:4700::1111"],
      nodes: [node.id],
      node_groups: ["group-1"],
    })
  })

  it("shows allocated addresses read-only when editing an IPv6 subnet", async () => {
    let updateBody: Record<string, unknown> | undefined

    mockNetworkReads()
    panel.on("PUT /api/v1/ipv6-subnets/subnet-1", async (request) => {
      updateBody = (await request.json()) as Record<string, unknown>

      return json(subnet)
    })

    renderApp("/admin/network")

    await screen.findByText("public-v6")
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for public-v6" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }))
    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("2001:db8:1::2")).toBeInTheDocument()
    expect(
      within(dialog).queryByRole("button", { name: /^Remove 2001/ }),
    ).not.toBeInTheDocument()
    const nameInput = within(dialog).getByLabelText("Name")
    await userEvent.clear(nameInput)
    await userEvent.type(nameInput, "renamed-v6")
    await userEvent.click(within(dialog).getByRole("button", { name: "Save" }))
    await waitFor(() => {
      expect(updateBody).toBeDefined()
    })
    expect(updateBody).toEqual({
      name: "renamed-v6",
      mode: "address",
      dns_servers: ["2606:4700:4700::1111"],
      nodes: [node.id],
      node_groups: ["group-1"],
    })
  })

  it("shows the subnet mode and grants a router prefix to a server", async () => {
    let grantBody: Record<string, unknown> | undefined
    const mixed = {
      ...subnet,
      cidr: "2001:db8:1::/56",
      mode: "mixed",
      router_prefixes: ["2001:db8:1:1::/64"],
    } satisfies Ipv6SubnetView
    const host = {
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
    panel.on("GET /api/v1/ip-pools", () => json(page([pool])))
    panel.on("GET /api/v1/ipv6-subnets", () => json(page([mixed])))
    panel.on("GET /api/v1/nodes", () => json(page([node])))
    panel.on("GET /api/v1/node-groups", () => json(page([nodeGroup])))
    panel.on("GET /api/v1/servers", () => json(page([host])))
    panel.on(
      "POST /api/v1/ipv6-subnets/subnet-1/router-prefixes",
      async (request) => {
        grantBody = (await request.json()) as Record<string, unknown>
        return json(
          { prefix: "2001:db8:1:2::/64", router: "2001:db8:1:2::1" },
          201,
        )
      },
    )

    renderApp("/admin/network")

    expect(await screen.findByText("Both")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for public-v6" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }))
    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("2001:db8:1:1::/64")).toBeInTheDocument()
    await userEvent.click(within(dialog).getByLabelText("Server"))
    await userEvent.click(await screen.findByRole("option", { name: "alpha" }))
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Grant prefix" }),
    )
    await waitFor(() => {
      expect(grantBody).toBeDefined()
    })
    expect(grantBody).toEqual({ server_id: host.id })
  })
})
