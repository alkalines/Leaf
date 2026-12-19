import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  ActivityView,
  AuditEntryView,
  DatabaseHostView,
  EggView,
  HealthReportView,
  MountView,
  PanelLogView,
  PanelSettingsResponse,
  PublicBrandingView,
  UserView,
  WebhookView,
} from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The admin screens for the Pelican parity surfaces.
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

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

/// Full-app tests load the generated route tree on a cold transform cache.
const SLOW = { timeout: 60_000 }

const egg = {
  id: "egg-1",
  version: "1.0.0",
  name: "Vanilla",
  identifier: "vanilla",
  author: "Leaf",
  description: "Minecraft server",
  docker_images: ["ghcr.io/leaf/vanilla:1"],
  startup_commands: ["java -jar server.jar"],
  features: [],
  file_denylist: [],
  force_outgoing_ip: false,
  tags: [],
} satisfies EggView

const mount = {
  id: "mount-1",
  name: "Shared data",
  description: "Shared volume",
  source: "/srv/shared",
  target: "/mnt/shared",
  read_only: false,
  user_mountable: true,
  nodes: [],
  eggs: [],
  servers: [],
} satisfies MountView

const databaseHost = {
  id: "dbhost-1",
  name: "db-primary",
  hostname: "db.example.com",
  port: 3306,
  username: "leaf",
  max_databases: 10,
  database_count: 0,
  full: false,
  has_credentials: true,
  nodes: [],
} satisfies DatabaseHostView

const webhook = {
  id: "webhook-1",
  name: "Power events",
  description: null,
  endpoint: "https://hooks.example.com/leaf",
  events: ["server:power.start"],
  type: "generic",
  payload_template: null,
  headers: {},
  scope: "global",
  server_id: null,
  deleted: false,
} satisfies WebhookView

const activity = {
  id: "activity-1",
  event: "server:power.start",
  at: "2026-12-18T10:00:00Z",
  actor_id: admin.id,
  ip: "127.0.0.1",
  description: "started the server",
  properties: {},
  access_token: null,
  subjects: [{ kind: "server", id: "server-1" }],
} satisfies ActivityView

const auditEntry = {
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  event_id: "6a1c1f1e-0000-4000-8000-0000000000b2",
  sequence: 1,
  occurred_at: "2026-12-18T10:00:00Z",
  recorded_at: "2026-12-18T10:00:01Z",
  category: "server",
  event: "server.created",
  outcome: "success",
  actor: {
    kind: "user",
    id: admin.id,
    label: admin.email,
    role: "admin",
    auth_method: "session",
    token_id: null,
  },
  organization_id: null,
  server_id: null,
  node_id: null,
  subjects: [{ kind: "server", id: "server-1", label: "server-1" }],
  changes: [],
  properties: {},
  ip: "127.0.0.1",
  user_agent: "Test Browser",
  correlation_id: "6a1c1f1e-0000-4000-8000-0000000000c1",
  intent_id: null,
  source: "panel",
  prev_hash: null,
  hash: "abc123",
} satisfies AuditEntryView

const healthReport = {
  status: "failed",
  checked_at: "2026-12-18T10:00:00Z",
  checks: [
    {
      id: "database",
      title: "Database",
      status: "failed",
      message: "unreachable",
    },
  ],
} satisfies HealthReportView

const logFile = {
  name: "app.log",
  size_bytes: 128,
  levels: { trace: 0, debug: 0, info: 10, warning: 1, error: 0 },
} satisfies PanelLogView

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

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/users/me", () => json(admin))
})

describe("the admin eggs screen", () => {
  it("lists eggs and creates one", { timeout: 60_000 }, async () => {
    let created: unknown
    panel.on("GET /api/v1/eggs", () => json(page([egg])))
    panel.on("GET /api/v1/egg-catalog", () => json(page([])))
    panel.on("POST /api/v1/eggs", async (request) => {
      created = await request.json()
      return json(egg, 201)
    })

    renderApp("/admin/eggs")

    expect(await screen.findByText("Vanilla", {}, SLOW)).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Create egg" }))
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Name"), "Paper")
    await userEvent.type(
      within(sheet).getByLabelText("Docker images (comma-separated)"),
      "ghcr.io/paper:1",
    )
    await userEvent.type(
      within(sheet).getByLabelText("Startup commands (comma-separated)"),
      "java -jar paper.jar",
    )
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Create egg" }),
    )

    await waitFor(() => {
      expect(created).toMatchObject({
        name: "Paper",
        docker_images: ["ghcr.io/paper:1"],
        startup_commands: ["java -jar paper.jar"],
      })
    })
  })
})

describe("the admin mounts screen", () => {
  it("lists mounts and creates one", { timeout: 60_000 }, async () => {
    let created: unknown
    panel.on("GET /api/v1/mounts", () => json(page([mount])))
    panel.on("POST /api/v1/mounts", async (request) => {
      created = await request.json()
      return json(mount, 201)
    })

    renderApp("/admin/mounts")

    expect(await screen.findByText("Shared data", {}, SLOW)).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Create mount" }))
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Name"), "Media")
    await userEvent.type(
      within(sheet).getByLabelText("Source path"),
      "/srv/media",
    )
    await userEvent.type(
      within(sheet).getByLabelText("Target path"),
      "/mnt/media",
    )
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Create mount" }),
    )

    await waitFor(() => {
      expect(created).toMatchObject({
        name: "Media",
        source: "/srv/media",
        target: "/mnt/media",
      })
    })
  })
})

describe("the admin database hosts screen", () => {
  it("lists hosts and creates one", async () => {
    let created: unknown
    panel.on("GET /api/v1/database-hosts", () => json(page([databaseHost])))
    panel.on("POST /api/v1/database-hosts", async (request) => {
      created = await request.json()
      return json(databaseHost, 201)
    })

    renderApp("/admin/databases")

    expect(await screen.findByText("db-primary")).toBeInTheDocument()
    expect(screen.getByText("db.example.com:3306")).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Create host" }))
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Name"), "db-replica")
    await userEvent.type(
      within(sheet).getByLabelText("Hostname"),
      "db2.example.com",
    )
    await userEvent.type(within(sheet).getByLabelText("Admin username"), "root")
    await userEvent.type(
      within(sheet).getByLabelText("Admin password"),
      "secret",
    )
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Create host" }),
    )

    await waitFor(() => {
      expect(created).toMatchObject({
        name: "db-replica",
        hostname: "db2.example.com",
        port: 3306,
        username: "root",
        password: "secret",
      })
    })
  })
})

describe("the admin webhooks screen", () => {
  it("lists webhooks and queues a test delivery", async () => {
    panel.on("GET /api/v1/webhooks", () => json(page([webhook])))
    panel.on("GET /api/v1/webhooks/types", () =>
      json(page([{ name: "generic", payload_template: null, max_retries: 3 }])),
    )
    panel.on("GET /api/v1/webhooks/events", () =>
      json(page([{ name: "server:power.start", label: "Power start" }])),
    )
    panel.on("POST /api/v1/webhooks/webhook-1/test", () =>
      json(
        {
          id: "delivery-1",
          event: "server:power.start",
          endpoint_host: "hooks.example.com",
          payload: {},
          success: true,
          status: 200,
          error: null,
          attempted_at: "2026-12-18T10:00:00Z",
        },
        202,
      ),
    )

    renderApp("/admin/webhooks")

    expect(await screen.findByText("Power events")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Power events" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Test" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            call.url.endsWith("/api/v1/webhooks/webhook-1/test"),
        ),
      ).toBe(true)
    })
  })
})

describe("the admin health screen", () => {
  it("lists checks and refreshes the report", async () => {
    panel.on("GET /api/v1/panel/health", () => json(healthReport))
    panel.on("POST /api/v1/panel/health/refresh", () =>
      json({
        ...healthReport,
        status: "ok",
        checks: [
          {
            id: "database",
            title: "Database",
            status: "ok",
            message: "healthy",
          },
        ],
      }),
    )

    renderApp("/admin/health")

    expect(await screen.findByText("Database")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Refresh checks" }),
    )

    expect(await screen.findByText("healthy")).toBeInTheDocument()
  })
})

describe("the admin logs screen", () => {
  it("lists logs and views a file tail", async () => {
    panel.on("GET /api/v1/panel/logs", () => json(page([logFile])))
    panel.on("GET /api/v1/panel/logs/app.log/tail", () =>
      json({ name: "app.log", lines: ["line one", "line two"] }),
    )

    renderApp("/admin/logs")

    expect(await screen.findByText("app.log")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for app.log" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "View tail" }))

    expect(await screen.findByText(/line one/)).toBeInTheDocument()
  })
})

describe("the admin activity screen", () => {
  it("lists the global activity feed", async () => {
    panel.on("GET /api/v1/admin/activity", () => json(page([activity])))

    renderApp("/admin/activity")

    expect(await screen.findByText("server:power.start")).toBeInTheDocument()
    expect(screen.getByText("started the server")).toBeInTheDocument()
  })
})

describe("the admin extensions screen", () => {
  it("saves extension host settings", async () => {
    let saved: Record<string, unknown> | undefined
    panel.on("GET /api/v1/extensions", () => json(page([])))
    panel.on("GET /api/v1/settings", () => json(runtimeSettings))
    panel.on("PUT /api/v1/settings", async (request) => {
      saved = (await request.json()) as Record<string, unknown>
      return json({
        ...runtimeSettings,
        extensions: { ...runtimeSettings.extensions, safe_mode: true },
      })
    })

    renderApp("/admin/extensions")

    expect(
      await screen.findByRole("heading", { name: "Extensions" }),
    ).toBeInTheDocument()
    await userEvent.click(await screen.findByLabelText("Safe mode"))
    await userEvent.click(
      screen.getByRole("button", { name: "Save extension settings" }),
    )

    await waitFor(() => {
      expect(saved).toMatchObject({ extension_safe_mode: true })
    })
  })
})

describe("the account activity screen", () => {
  it("lists the signed-in account's activity", async () => {
    panel.on("GET /api/v1/me/audit-logs", () =>
      json({ data: [auditEntry], meta: { next_cursor: null } }),
    )

    renderApp("/settings/activity")

    expect(
      await screen.findByRole("heading", { name: "Activity" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("server.created")).toBeInTheDocument()
  })
})
