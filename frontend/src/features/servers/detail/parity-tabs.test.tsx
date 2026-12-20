import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  AuditEntryView,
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
  id: "audit-1",
  event_id: "audit-event-1",
  sequence: 1,
  occurred_at: "2026-12-18T10:00:00Z",
  recorded_at: "2026-12-18T10:00:01Z",
  category: "server",
  event: "server:power.start",
  outcome: "success",
  actor: {
    kind: "user",
    id: admin.id,
    label: admin.email,
    role: null,
    auth_method: "session",
    token_id: null,
  },
  organization_id: null,
  server_id: server.id,
  node_id: null,
  subjects: [{ kind: "server", id: server.id, label: "web-1" }],
  changes: [],
  properties: {},
  ip: "127.0.0.1",
  user_agent: null,
  correlation_id: "c1",
  intent_id: null,
  source: "panel",
  prev_hash: null,
  hash: "abc123",
} satisfies AuditEntryView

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
  panel.on(`GET /api/v1/servers/${server.id}/allocations`, () => json(page([])))
  panel.on(`GET /api/v1/servers/${server.id}/sftp/credentials`, () =>
    json(null),
  )
  panel.on("GET /api/v1/webhooks", () => json(page([])))
  panel.on("GET /api/v1/task-types", () => json(page(baseTaskTypes)))
})

describe("the server parity pages", () => {
  it(
    "shows schedules, databases, mounts, startup, and activity on their routes",
    {
      timeout: 60_000,
    },
    async () => {
      panel.on(`GET /api/v1/servers/${server.id}/schedules`, () =>
        json(page([schedule])),
      )
      panel.on(`GET /api/v1/servers/${server.id}/databases`, () =>
        json(page([database])),
      )
      panel.on(`GET /api/v1/servers/${server.id}/volumes`, () => json(page([])))
      panel.on(`GET /api/v1/servers/${server.id}/disks`, () => json(page([])))
      panel.on(`GET /api/v1/servers/${server.id}/mounts`, () =>
        json(page([mount])),
      )
      panel.on(`GET /api/v1/servers/${server.id}/startup`, () => json(startup))
      panel.on(`GET /api/v1/servers/${server.id}/audit-logs`, () =>
        json({ data: [activity], meta: { next_cursor: null } }),
      )

      renderApp(`/servers/${server.id}`)

      expect(
        await screen.findByRole("heading", { name: "Console" }, SLOW),
      ).toBeInTheDocument()
      const nav = await screen.findByRole("navigation", { name: "Server" })

      await userEvent.click(
        within(nav).getByRole("link", { name: "Schedules" }),
      )
      expect(await screen.findByText("Nightly restart")).toBeInTheDocument()

      await userEvent.click(
        within(nav).getByRole("link", { name: "Databases" }),
      )
      expect(await screen.findByText("s1_app")).toBeInTheDocument()

      await userEvent.click(
        within(nav).getByRole("link", { name: "Volumes & Disks" }),
      )
      expect(await screen.findByText("Shared data")).toBeInTheDocument()

      await userEvent.click(within(nav).getByRole("link", { name: "Startup" }))
      expect(
        (await screen.findAllByText(/java -jar server.jar/)).length,
      ).toBeGreaterThan(0)

      await userEvent.click(
        within(nav).getByRole("link", { name: "Activity Log" }),
      )
      expect(await screen.findByText("server:power.start")).toBeInTheDocument()
      expect(
        panel.calls.some(
          (call) =>
            new URL(call.url).pathname ===
            `/api/v1/servers/${server.id}/audit-logs`,
        ),
      ).toBe(true)
      expect(
        panel.calls.some(
          (call) =>
            new URL(call.url).pathname ===
            `/api/v1/servers/${server.id}/activity`,
        ),
      ).toBe(false)
      expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
    },
  )

  it(
    "offers extension task types and extension subuser permissions",
    {
      timeout: 60_000,
    },
    async () => {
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
        `GET /api/v1/servers/${server.id}/schedules/${schedule.id}`,
        () => json(schedule),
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
      panel.on(
        `POST /api/v1/servers/${server.id}/subusers`,
        async (request) => {
          addedSubuser = await request.json()

          return json(subuser, 201)
        },
      )

      renderApp(`/servers/${server.id}`)

      expect(
        await screen.findByRole("heading", { name: "Console" }, SLOW),
      ).toBeInTheDocument()
      const nav = await screen.findByRole("navigation", { name: "Server" })

      await userEvent.click(
        within(nav).getByRole("link", { name: "Schedules" }),
      )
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
    },
  )

  it(
    "creates, rotates, and deletes a server database",
    {
      timeout: 60_000,
    },
    async () => {
      let created: unknown
      let rotated = false
      let deleted = false
      panel.on(`GET /api/v1/servers/${server.id}/databases`, () =>
        json(page([database])),
      )
      panel.on(
        `POST /api/v1/servers/${server.id}/databases`,
        async (request) => {
          created = await request.json()

          return json(database, 201)
        },
      )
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
        await screen.findByRole(
          "heading",
          { name: "Databases", level: 1 },
          SLOW,
        ),
      ).toBeInTheDocument()
      expect(await screen.findByText("s1_app")).toBeInTheDocument()

      await userEvent.click(
        screen.getByRole("button", { name: "Create database" }),
      )
      const sheet = await screen.findByRole("dialog")
      await userEvent.type(
        within(sheet).getByLabelText("Name (optional)"),
        "app",
      )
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
      expect(
        await screen.findByText("New password: secret"),
      ).toBeInTheDocument()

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
    },
  )

  it(
    "attaches and detaches a mount on the Volumes & Disks page",
    {
      timeout: 60_000,
    },
    async () => {
      let attached: unknown
      let detached = false
      panel.on(`GET /api/v1/servers/${server.id}/volumes`, () => json(page([])))
      panel.on(`GET /api/v1/servers/${server.id}/disks`, () => json(page([])))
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

      renderApp(`/servers/${server.id}/storage`)

      expect(
        await screen.findByRole("heading", { name: "Volumes & Disks" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("Shared data")).toBeInTheDocument()

      await userEvent.click(
        screen.getByRole("button", { name: "Attach mount" }),
      )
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
    },
  )

  it(
    "creates a schedule and saves startup settings",
    {
      timeout: 60_000,
    },
    async () => {
      let createdSchedule: unknown
      let savedVariable: unknown
      panel.on(`GET /api/v1/servers/${server.id}/schedules`, () =>
        json(page([schedule])),
      )
      panel.on(
        `POST /api/v1/servers/${server.id}/schedules`,
        async (request) => {
          createdSchedule = await request.json()

          return json(schedule, 201)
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
        await screen.findByRole(
          "heading",
          { name: "Schedules", level: 1 },
          SLOW,
        ),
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
    },
  )

  it(
    "shows the Notifications placeholder in Server Settings",
    {
      timeout: 60_000,
    },
    async () => {
      renderApp(`/servers/${server.id}/settings`)

      const nav = await screen.findByRole(
        "navigation",
        { name: "Server" },
        SLOW,
      )
      for (const label of [
        "Firewall",
        "Allocations",
        "Mounts",
        "Notifications",
        "Transfers",
        "Webhooks",
      ]) {
        expect(
          within(nav).queryByRole("link", { name: label }),
        ).not.toBeInTheDocument()
      }
      expect(
        await screen.findByRole("heading", { name: "Notifications" }, SLOW),
      ).toBeInTheDocument()
      const blurred = document.querySelector('[data-slot="table-placeholder"]')
      expect(blurred).not.toBeNull()
      expect(blurred?.querySelector("table")).not.toBeNull()
      const placeholder = await screen.findByText("To be constructed")
      expect(placeholder).toBeInTheDocument()
      const overlay = placeholder.closest('[data-slot="empty-state"]')
      const cell = overlay?.parentElement
      expect(cell).not.toHaveClass("absolute")
      expect(cell?.parentElement).toHaveClass("grid")
      expect(
        cell?.parentElement?.querySelector('[data-slot="table-placeholder"]'),
      ).not.toBeNull()
      expect(
        screen.getByText("Server notifications and webhooks are being built."),
      ).toBeInTheDocument()
      expect(
        screen.queryByRole("button", { name: "Create webhook" }),
      ).not.toBeInTheDocument()
    },
  )
})
