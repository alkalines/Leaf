import { screen, waitFor } from "@testing-library/react"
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
import { installPanel, json, type Panel } from "@/test/panel"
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
  panel.on("GET /api/v1/task-types", () =>
    json(
      page([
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
      ] satisfies TaskTypeView[]),
    ),
  )
})

describe("the server detail parity tabs", () => {
  it("shows schedules, databases, mounts, startup, notifications, and activity", {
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

    await userEvent.click(screen.getByRole("tab", { name: "Schedules" }))
    expect(await screen.findByText("Nightly restart")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("tab", { name: "Databases" }))
    expect(await screen.findByText("s1_app")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("tab", { name: "Mounts" }))
    expect(await screen.findByText("Shared data")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("tab", { name: "Startup" }))
    expect(
      (await screen.findAllByText(/java -jar server.jar/)).length,
    ).toBeGreaterThan(0)

    await userEvent.click(screen.getByRole("tab", { name: "Notifications" }))
    expect(
      await screen.findByText("Scheduled backup completion notifications"),
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole("tab", { name: "Activity" }))
    expect(await screen.findByText("server:power.start")).toBeInTheDocument()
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

    await userEvent.click(screen.getByRole("tab", { name: "Schedules" }))
    await userEvent.click(await screen.findByRole("button", { name: "Tasks" }))
    await userEvent.click(screen.getByRole("combobox", { name: "Action" }))
    expect(
      await screen.findByRole("option", { name: "power" }),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("option", { name: "announce (my-ext)" }),
    )
    await userEvent.click(screen.getByRole("button", { name: "Add task" }))
    await waitFor(() => {
      expect(addedTask).toMatchObject({ action: "announce" })
    })

    await userEvent.click(screen.getByRole("tab", { name: "Subusers" }))
    expect(await screen.findByText("moderation.announce")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("checkbox", { name: "moderation.announce" }),
    )
    await userEvent.type(screen.getByLabelText("Email"), "new@example.com")
    await userEvent.click(screen.getByRole("button", { name: "Add subuser" }))
    await waitFor(() => {
      expect(addedSubuser).toMatchObject({
        email: "new@example.com",
        permissions: expect.arrayContaining(["moderation.announce"]),
      })
    })
  })
})
