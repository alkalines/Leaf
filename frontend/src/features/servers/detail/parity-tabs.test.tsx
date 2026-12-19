import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  ActivityView,
  MountView,
  PublicBrandingView,
  ScheduleView,
  ServerDatabaseView,
  ServerPermissionCatalogView,
  ServerView,
  StartupView,
  SubuserView,
  TaskTypeView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

let panel: Panel

const SLOW = { timeout: 60_000 }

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

const server = {
  id: "server-1",
  owner_id: admin.id,
  owner_type: "user",
  node_id: "node-1",
  name: "game-server",
  kind: "game",
  status: "stopped",
  short_id: "game0001",
  skip_install_scripts: false,
  installed: true,
  docker_labels: {},
  cores: 2,
  memory_mb: 1024,
  disk_gb: 10,
  image: "ghcr.io/leaf/vanilla:1",
  notes: "",
  tags: [],
  locked: false,
  rescue_enabled: false,
  suspended: false,
  reinstall_limit: 0,
  reinstall_count: 0,
  bandwidth_limit_gb: 0,
  bandwidth_used_bytes: 0,
  bandwidth_suspended: false,
  speed_cap_upload_mbps: 0,
  speed_cap_download_mbps: 0,
  speed_cap_interface_mbps: 0,
  vnc_keymap: "en-us",
  swap_mb: 0,
  io_weight: 500,
  cpu_percent: 0,
  oom_killer: true,
  database_limit: 0,
  allocation_limit: 0,
  backup_limit: 0,
  advanced: {
    boot_order: [],
    cpu_mode: "host",
    cpu_pinning: [],
    disk_cache: "none",
    io_mode: "threads",
    mac_anti_spoofing: false,
    memory_overcommit_percent: 100,
    numa: false,
  },
} satisfies ServerView

const schedule = {
  id: "schedule-1",
  server_id: server.id,
  name: "Nightly restart",
  minute: "0",
  hour: "4",
  day_of_month: "*",
  month: "*",
  day_of_week: "*",
  timezone: "UTC",
  active: true,
  online_only: false,
  next_run_at: "2026-12-19T04:00:00Z",
  created_at: "2026-12-18T10:00:00Z",
  updated_at: "2026-12-18T10:00:00Z",
  tasks: [],
} satisfies ScheduleView

const database = {
  id: "database-1",
  host_id: "dbhost-1",
  name: "s1_app",
  username: "s1_user",
  remote: "%",
  password: null,
  max_connections: null,
} satisfies ServerDatabaseView

const mount = {
  id: "mount-1",
  name: "Shared data",
  description: null,
  source: "/srv/shared",
  target: "/mnt/shared",
  read_only: false,
  user_mountable: true,
  nodes: [],
  eggs: [],
  servers: [server.id],
} satisfies MountView

const startup = {
  egg_id: "egg-1",
  image: "ghcr.io/leaf/vanilla:1",
  images: ["ghcr.io/leaf/vanilla:1"],
  startup: "java -jar server.jar",
  startup_commands: ["java -jar server.jar"],
  resolved_startup: "java -jar server.jar",
  variables: [],
} satisfies StartupView

const activity = {
  id: "activity-1",
  event: "server:power.start",
  at: "2026-12-18T10:00:00Z",
  actor_id: admin.id,
  ip: "127.0.0.1",
  description: "started the server",
  properties: {},
  access_token: null,
  subjects: [{ kind: "server", id: server.id }],
} satisfies ActivityView

const transfer = {
  id: "transfer-1",
  server_id: server.id,
  source_node: "node-1",
  target_node: "node-2",
  status: "pending",
  allocations: [],
  backups: [],
  created_at: "2026-12-18T10:00:00Z",
  finished_at: null,
  error: null,
}

const webhook = {
  id: "webhook-1",
  name: "Power events",
  description: null,
  endpoint: "https://hooks.example.com/leaf",
  events: ["server:power.start"],
  type: "generic",
  payload_template: null,
  headers: {},
  scope: "server",
  server_id: server.id,
  deleted: false,
}

const baseTaskTypes = [
  {
    action: "power",
    permissions: ["control.start", "control.stop", "control.restart"],
    extension: null,
  },
  {
    action: "command",
    permissions: ["control.console"],
    extension: null,
  },
  {
    action: "delete_files",
    permissions: ["file.delete"],
    extension: null,
  },
  {
    action: "backup",
    permissions: ["backup.create"],
    extension: null,
  },
] satisfies TaskTypeView[]

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () =>
    json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
  )
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/users/me", () => json(admin))
  panel.on(`GET /api/v1/servers/${server.id}`, () => json(server))
  panel.on(`GET /api/v1/servers/${server.id}/power-actions`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server.id}/access`, () =>
    json({ full_access: true, permissions: [] }),
  )
  panel.on(`GET /api/v1/servers/${server.id}/addresses`, () => json(page([])))
  panel.on("GET /api/v1/task-types", () => json(page(baseTaskTypes)))
})

describe("the server parity pages", () => {
  it("shows schedules, databases, mounts, startup, notifications, and activity on their routes", {
    timeout: 60_000,
  }, async () => {
    panel.on(`GET /api/v1/servers/${server.id}/schedules`, () =>
      json(page([schedule])),
    )
    panel.on(`GET /api/v1/servers/${server.id}/databases`, () =>
      json(page([database])),
    )
    panel.on(`GET /api/v1/servers/${server.id}/mounts`, () =>
      json(page([mount])),
    )
    panel.on(`GET /api/v1/servers/${server.id}/startup`, () => json(startup))
    panel.on(`GET /api/v1/servers/${server.id}/notification-preferences`, () =>
      json({ manual_backup: false, scheduled_backup: true }),
    )
    panel.on(`GET /api/v1/servers/${server.id}/activity`, () =>
      json(page([activity])),
    )

    renderApp(`/servers/${server.id}`)

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    const nav = await screen.findByRole("navigation", { name: "Server" })

    await userEvent.click(within(nav).getByRole("link", { name: "Schedules" }))
    expect(await screen.findByText("Nightly restart")).toBeInTheDocument()

    await userEvent.click(within(nav).getByRole("link", { name: "Databases" }))
    expect(await screen.findByText("s1_app")).toBeInTheDocument()

    await userEvent.click(within(nav).getByRole("link", { name: "Mounts" }))
    expect(await screen.findByText("Shared data")).toBeInTheDocument()

    await userEvent.click(within(nav).getByRole("link", { name: "Startup" }))
    expect(
      (await screen.findAllByText(/java -jar server.jar/)).length,
    ).toBeGreaterThan(0)

    await userEvent.click(
      within(nav).getByRole("link", { name: "Notifications" }),
    )
    expect(
      await screen.findByText("Scheduled backup completion notifications"),
    ).toBeInTheDocument()

    await userEvent.click(
      within(nav).getByRole("link", { name: "Activity Log" }),
    )
    expect(await screen.findByText("server:power.start")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname ===
          `/api/v1/servers/${server.id}/activity`,
      ),
    ).toBe(true)
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname ===
          `/api/v1/servers/${server.id}/audit-logs`,
      ),
    ).toBe(false)
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
  })

  it("offers extension task types and extension subuser permissions", {
    timeout: 60_000,
  }, async () => {
    const taskTypes = [
      {
        action: "power",
        permissions: ["control.start", "control.stop", "control.restart"],
        extension: null,
      },
      {
        action: "announce",
        permissions: ["control.console"],
        extension: "my-ext",
      },
    ] satisfies TaskTypeView[]
    const permissionCatalog = {
      groups: [
        {
          area: "control",
          permissions: ["control.start", "control.stop", "control.restart"],
        },
        { area: "moderation", permissions: ["moderation.announce"] },
      ],
    } satisfies ServerPermissionCatalogView
    const subuser = {
      user_id: "subuser-1",
      email: "new@example.com",
      permissions: ["websocket.connect", "moderation.announce"],
    } satisfies SubuserView
    let addedTask: unknown
    let addedSubuser: unknown

    panel.on("GET /api/v1/task-types", () => json(page(taskTypes)))
    panel.on(`GET /api/v1/servers/${server.id}/schedules`, () =>
      json(page([schedule])),
    )
    panel.on(
      `POST /api/v1/servers/${server.id}/schedules/${schedule.id}/tasks`,
      async (request) => {
        addedTask = await request.json()

        return json({}, 201)
      },
    )
    panel.on(`GET /api/v1/servers/${server.id}/subusers`, () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )
    panel.on("GET /api/v1/server-permissions", () => json(permissionCatalog))
    panel.on(`POST /api/v1/servers/${server.id}/subusers`, async (request) => {
      addedSubuser = await request.json()

      return json(subuser, 201)
    })

    renderApp(`/servers/${server.id}`)

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    const nav = await screen.findByRole("navigation", { name: "Server" })

    await userEvent.click(within(nav).getByRole("link", { name: "Schedules" }))
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Actions for Nightly restart",
      }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Tasks" }))
    await userEvent.click(
      await screen.findByRole("button", { name: "Add task" }),
    )
    const taskSheet = await screen.findByRole("dialog")
    await userEvent.click(
      within(taskSheet).getByRole("combobox", { name: "Action" }),
    )
    await userEvent.click(
      await screen.findByRole("option", { name: "announce (my-ext)" }),
    )
    await userEvent.click(
      within(taskSheet).getByRole("button", { name: "Add task" }),
    )
    await waitFor(() => {
      expect(addedTask).toMatchObject({ action: "announce" })
    })

    await userEvent.click(
      within(nav).getByRole("link", { name: "Access Control" }),
    )
    expect(
      await screen.findByRole("heading", { name: "Access Control" }),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("button", { name: "Add subuser" }),
    )
    const subuserSheet = await screen.findByRole("dialog")
    const moderation = within(subuserSheet).getByRole("group", {
      name: "Moderation",
    })
    await userEvent.click(
      within(moderation).getByRole("checkbox", { name: "Announce" }),
    )
    await userEvent.type(
      within(subuserSheet).getByLabelText("Email"),
      "new@example.com",
    )
    await userEvent.click(
      within(subuserSheet).getByRole("button", { name: "Add" }),
    )
    await waitFor(() => {
      expect(addedSubuser).toMatchObject({
        email: "new@example.com",
        permissions: expect.arrayContaining(["moderation.announce"]),
      })
    })
  })

  it("creates, rotates, and deletes a server database", {
    timeout: 60_000,
  }, async () => {
    let created: unknown
    let rotated = false
    let deleted = false
    panel.on(`GET /api/v1/servers/${server.id}/databases`, () =>
      json(page([database])),
    )
    panel.on(`POST /api/v1/servers/${server.id}/databases`, async (request) => {
      created = await request.json()

      return json(database, 201)
    })
    panel.on(
      `POST /api/v1/servers/${server.id}/databases/${database.id}/rotate-password`,
      () => {
        rotated = true

        return json({ ...database, password: "secret" })
      },
    )
    panel.on(
      `DELETE /api/v1/servers/${server.id}/databases/${database.id}`,
      () => {
        deleted = true

        return new Response(null, { status: 204 })
      },
    )

    renderApp(`/servers/${server.id}/databases`)

    expect(
      await screen.findByRole("heading", { name: "Databases", level: 1 }, SLOW),
    ).toBeInTheDocument()
    expect(await screen.findByText("s1_app")).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Create database" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Name (optional)"), "app")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Create database" }),
    )
    await waitFor(() => {
      expect(created).toMatchObject({ name: "app", remote: "%" })
    })

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for s1_app" }),
    )
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Rotate password" }),
    )
    await waitFor(() => {
      expect(rotated).toBe(true)
    })
    expect(await screen.findByText("New password: secret")).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for s1_app" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))
    const dialog = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Delete" }),
    )
    await waitFor(() => {
      expect(deleted).toBe(true)
    })
  })

  it("attaches and detaches a mount", {
    timeout: 60_000,
  }, async () => {
    let attached: unknown
    let detached = false
    panel.on(`GET /api/v1/servers/${server.id}/mounts`, () =>
      json(page([mount])),
    )
    panel.on(`POST /api/v1/servers/${server.id}/mounts`, async (request) => {
      attached = await request.json()

      return new Response(null, { status: 204 })
    })
    panel.on(`DELETE /api/v1/servers/${server.id}/mounts/${mount.id}`, () => {
      detached = true

      return new Response(null, { status: 204 })
    })

    renderApp(`/servers/${server.id}/mounts`)

    expect(
      await screen.findByRole("heading", { name: "Mounts", level: 1 }, SLOW),
    ).toBeInTheDocument()
    expect(await screen.findByText("Shared data")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Attach mount" }))
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Mount id"), "mount-2")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Attach mount" }),
    )
    await waitFor(() => {
      expect(attached).toMatchObject({ mount_id: "mount-2" })
    })

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Shared data" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Detach" }))
    const dialog = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Detach" }),
    )
    await waitFor(() => {
      expect(detached).toBe(true)
    })
  })

  it("creates a schedule and saves notification and startup settings", {
    timeout: 60_000,
  }, async () => {
    let createdSchedule: unknown
    let savedPreferences: unknown
    let savedVariable: unknown
    panel.on(`GET /api/v1/servers/${server.id}/schedules`, () =>
      json(page([schedule])),
    )
    panel.on(`POST /api/v1/servers/${server.id}/schedules`, async (request) => {
      createdSchedule = await request.json()

      return json(schedule, 201)
    })
    panel.on(`GET /api/v1/servers/${server.id}/notification-preferences`, () =>
      json({ manual_backup: false, scheduled_backup: true }),
    )
    panel.on(
      `PUT /api/v1/servers/${server.id}/notification-preferences`,
      async (request) => {
        savedPreferences = await request.json()

        return json({ manual_backup: false, scheduled_backup: false })
      },
    )
    panel.on(`GET /api/v1/servers/${server.id}/startup`, () => json(startup))
    panel.on(
      `PUT /api/v1/servers/${server.id}/startup/variable`,
      async (request) => {
        savedVariable = await request.json()

        return json(startup)
      },
    )

    const scheduleView = renderApp(`/servers/${server.id}/schedules`)

    expect(
      await screen.findByRole("heading", { name: "Schedules", level: 1 }, SLOW),
    ).toBeInTheDocument()
    expect(await screen.findByText("Nightly restart")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Create schedule" }),
    )
    const scheduleSheet = await screen.findByRole("dialog")
    await userEvent.type(
      within(scheduleSheet).getByLabelText("Name"),
      "Daily backup",
    )
    await userEvent.click(
      within(scheduleSheet).getByRole("button", { name: "Create schedule" }),
    )
    await waitFor(() => {
      expect(createdSchedule).toMatchObject({
        name: "Daily backup",
        minute: "0",
        hour: "0",
        day_of_month: "*",
        month: "*",
        day_of_week: "*",
        timezone: "UTC",
      })
    })

    scheduleView.unmount()
    const notificationsView = renderApp(`/servers/${server.id}/notifications`)
    expect(
      await screen.findByRole(
        "heading",
        { name: "Notifications", level: 1 },
        SLOW,
      ),
    ).toBeInTheDocument()
    const scheduled = await screen.findByRole("switch", {
      name: "Scheduled backup completion notifications",
    })
    await waitFor(() => {
      expect(scheduled).toHaveAttribute("aria-checked", "true")
    })
    await userEvent.click(scheduled)
    await userEvent.click(
      screen.getByRole("button", { name: "Save preferences" }),
    )
    await waitFor(() => {
      expect(savedPreferences).toMatchObject({
        manual_backup: false,
        scheduled_backup: false,
      })
    })

    notificationsView.unmount()
    renderApp(`/servers/${server.id}/startup`)
    expect(
      await screen.findByRole("heading", { name: "Startup", level: 1 }, SLOW),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("button", { name: "Update variable" }),
    )
    const variableSheet = await screen.findByRole("dialog")
    await userEvent.type(
      within(variableSheet).getByLabelText("Variable environment name"),
      "SERVER_NAME",
    )
    await userEvent.type(
      within(variableSheet).getByLabelText("Value"),
      "survival",
    )
    await userEvent.click(
      within(variableSheet).getByRole("button", { name: "Update variable" }),
    )
    await waitFor(() => {
      expect(savedVariable).toMatchObject({
        key: "SERVER_NAME",
        value: "survival",
      })
    })
  })

  it("starts and cancels a transfer and manages server webhooks", {
    timeout: 60_000,
  }, async () => {
    let active = false
    let started: unknown
    let cancelled = false
    let createdWebhook: unknown
    let testedWebhook = false
    let deletedWebhook = false

    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: "node-2", name: "target-node", status: "online" }])),
    )
    panel.on(`GET /api/v1/servers/${server.id}/transfer`, () =>
      active ? json(transfer) : problem(404, "no transfer"),
    )
    panel.on(`POST /api/v1/servers/${server.id}/transfer`, async (request) => {
      started = await request.json()
      active = true

      return json(transfer, 202)
    })
    panel.on(`DELETE /api/v1/servers/${server.id}/transfer`, () => {
      cancelled = true
      active = false

      return json(transfer)
    })
    panel.on("GET /api/v1/webhooks", () => json(page([webhook])))
    panel.on("POST /api/v1/webhooks", async (request) => {
      createdWebhook = await request.json()

      return json(webhook, 201)
    })
    panel.on("POST /api/v1/webhooks/webhook-1/test", () => {
      testedWebhook = true

      return json({}, 202)
    })
    panel.on("DELETE /api/v1/webhooks/webhook-1", () => {
      deletedWebhook = true

      return new Response(null, { status: 204 })
    })

    const transfersView = renderApp(`/servers/${server.id}/transfers`)

    expect(
      await screen.findByRole("heading", { name: "Transfers", level: 1 }, SLOW),
    ).toBeInTheDocument()
    expect(await screen.findByText("No active transfer.")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Start transfer" }),
    )
    const transferSheet = await screen.findByRole("dialog")
    await userEvent.click(
      within(transferSheet).getByRole("combobox", { name: "Target node" }),
    )
    await userEvent.click(
      await screen.findByRole("option", { name: "target-node" }),
    )
    await userEvent.click(
      within(transferSheet).getByRole("button", { name: "Start transfer" }),
    )
    await waitFor(() => {
      expect(started).toMatchObject({ target_node: "node-2" })
    })
    expect(
      await screen.findByText("Status: pending from node-1 to node-2"),
    ).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Cancel transfer" }),
    )
    const cancelDialog = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(cancelDialog).getByRole("button", { name: "Cancel transfer" }),
    )
    await waitFor(() => {
      expect(cancelled).toBe(true)
    })

    transfersView.unmount()
    renderApp(`/servers/${server.id}/webhooks`)
    expect(
      await screen.findByRole("heading", { name: "Webhooks", level: 1 }, SLOW),
    ).toBeInTheDocument()
    expect(await screen.findByText("Power events")).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Create webhook" }),
    )
    const webhookSheet = await screen.findByRole("dialog")
    await userEvent.type(within(webhookSheet).getByLabelText("Name"), "Events")
    await userEvent.type(
      within(webhookSheet).getByLabelText("Endpoint URL"),
      "https://hooks.example.com/events",
    )
    await userEvent.type(
      within(webhookSheet).getByLabelText("Signing secret"),
      "secret",
    )
    await userEvent.click(
      within(webhookSheet).getByRole("button", { name: "Create webhook" }),
    )
    await waitFor(() => {
      expect(createdWebhook).toMatchObject({
        name: "Events",
        endpoint: "https://hooks.example.com/events",
        secret: "secret",
        scope: "server",
        server_id: server.id,
      })
    })

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Power events" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Test" }))
    await waitFor(() => {
      expect(testedWebhook).toBe(true)
    })

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Power events" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))
    const deleteDialog = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(deleteDialog).getByRole("button", { name: "Delete" }),
    )
    await waitFor(() => {
      expect(deletedWebhook).toBe(true)
    })
  })
})
