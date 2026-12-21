import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  AllocationView,
  AuditEntryView,
  ServerView,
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

function account(overrides: Partial<UserView>): UserView {
  return {
    id: "6a1c1f1e-0000-4000-8000-0000000000aa",
    email: "person@example.com",
    is_admin: false,
    two_factor_active: false,
    roles: [],
    permissions: [],
    email_verified: true,
    externally_managed: false,
    ...overrides,
  }
}

const owner = account({ id: "owner-1", email: "owner@example.com" })
const subuser = account({ id: "subuser-1", email: "subuser@example.com" })
const admin = account({
  id: "admin-1",
  email: "admin@example.com",
  is_admin: true,
  roles: ["Root Admin"],
  permissions: ["root admin"],
})

const server = {
  id: "server-1",
  owner_id: owner.id,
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
  allocation_limit: 2,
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

const allocation = {
  id: "allocation-1",
  node_id: server.node_id,
  server_id: server.id,
  ip: "203.0.113.10",
  address: "203.0.113.10:25565",
  port: 25565,
  alias: null,
  locked: false,
  notes: "",
  show_port: true,
} satisfies AllocationView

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

function openServer(
  viewer: UserView,
  access: unknown,
  path = `/servers/${server.id}`,
) {
  panel.on("GET /api/v1/users/me", () => json(viewer))
  panel.on(`GET /api/v1/servers/${server.id}/access`, () => json(access))
  renderApp(path)
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () =>
    json({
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
    }),
  )
  panel.on("GET /api/v1/organizations", () =>
    json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
  )
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/servers/${server.id}`, () => json(server))
  panel.on(`GET /api/v1/servers/${server.id}/power-actions`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server.id}/addresses`, () => json(page([])))
  panel.on(`GET /api/v1/servers/${server.id}/sftp/credentials`, () =>
    json(null),
  )
  panel.on("GET /api/v1/webhooks", () => json(page([])))
  panel.on(`GET /api/v1/servers/${server.id}/firewall`, () =>
    json({ rules: [] }),
  )
  panel.on(`GET /api/v1/servers/${server.id}/allocations`, () =>
    json(page([allocation])),
  )
})

describe("the server detail pages for each kind of caller", () => {
  it(
    "shows the owner the server pages and no administrator-only links",
    {
      timeout: 60_000,
    },
    async () => {
      openServer(owner, { full_access: true, permissions: [] })

      expect(
        await screen.findByRole("heading", { name: "Console" }, SLOW),
      ).toBeInTheDocument()
      const nav = await screen.findByRole("navigation", { name: "Server" })
      for (const label of [
        "Files",
        "Schedules",
        "Databases",
        "Network",
        "Startup",
        "Volumes & Disks",
        "Activity Log",
      ]) {
        expect(
          within(nav).getByRole("link", { name: label }),
        ).toBeInTheDocument()
      }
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
    },
  )

  it(
    "opens allocations from the sidebar and lets the owner manage them",
    {
      timeout: 60_000,
    },
    async () => {
      let added = false
      let madePrimary = false
      let released = false
      panel.on(`POST /api/v1/servers/${server.id}/allocations`, () => {
        added = true

        return json(allocation, 201)
      })
      panel.on(
        `PATCH /api/v1/servers/${server.id}/allocations/${allocation.id}`,
        async (request) => {
          const body = (await request.json()) as { primary?: boolean }
          madePrimary = body.primary === true

          return json(allocation)
        },
      )
      panel.on(
        `DELETE /api/v1/servers/${server.id}/allocations/${allocation.id}`,
        () => {
          released = true

          return new Response(null, { status: 204 })
        },
      )
      openServer(owner, { full_access: true, permissions: [] })

      expect(
        await screen.findByRole("heading", { name: "Console" }, SLOW),
      ).toBeInTheDocument()
      await userEvent.click(
        within(
          await screen.findByRole("navigation", { name: "Server" }),
        ).getByRole("link", { name: "Network" }),
      )

      expect(
        await screen.findByRole("heading", { name: "Firewall", level: 2 }),
      ).toBeInTheDocument()
      expect(await screen.findByText("203.0.113.10:25565")).toBeInTheDocument()
      expect(
        screen.getByRole("button", { name: "Add allocation" }),
      ).toBeInTheDocument()

      await userEvent.click(
        screen.getByRole("button", { name: "Add allocation" }),
      )
      await waitFor(() => {
        expect(added).toBe(true)
      })

      await userEvent.click(
        screen.getByRole("button", {
          name: "Actions for 203.0.113.10:25565",
        }),
      )
      await userEvent.click(
        screen.getByRole("menuitem", { name: "Make primary" }),
      )
      await waitFor(() => {
        expect(madePrimary).toBe(true)
      })

      await userEvent.click(
        screen.getByRole("button", {
          name: "Actions for 203.0.113.10:25565",
        }),
      )
      await userEvent.click(screen.getByRole("menuitem", { name: "Release" }))
      const dialog = await screen.findByRole("alertdialog")
      await userEvent.click(
        within(dialog).getByRole("button", { name: "Release" }),
      )
      await waitFor(() => {
        expect(released).toBe(true)
      })
    },
  )

  it(
    "edits an allocation alias from the server network page",
    {
      timeout: 60_000,
    },
    async () => {
      let currentAlias: string | null = null
      panel.on(`GET /api/v1/servers/${server.id}/allocations`, () =>
        json(page([{ ...allocation, alias: currentAlias }])),
      )
      panel.on(
        `PATCH /api/v1/servers/${server.id}/allocations/${allocation.id}`,
        async (request) => {
          const body = (await request.json()) as { alias?: string }
          currentAlias = body.alias?.trim() ? body.alias.trim() : null

          return json({ ...allocation, alias: currentAlias })
        },
      )
      openServer(owner, { full_access: true, permissions: [] })

      await screen.findByRole("heading", { name: "Console" }, SLOW)
      await userEvent.click(
        within(
          await screen.findByRole("navigation", { name: "Server" }),
        ).getByRole("link", { name: "Network" }),
      )
      await screen.findByText("203.0.113.10:25565")
      await userEvent.click(
        await screen.findByRole("button", {
          name: "Actions for 203.0.113.10:25565",
        }),
      )
      await userEvent.click(
        screen.getByRole("menuitem", { name: "Edit alias" }),
      )
      await userEvent.type(
        await screen.findByLabelText("Alias"),
        "play.example.com",
      )
      await userEvent.click(screen.getByRole("button", { name: "Save alias" }))

      expect(
        await screen.findByText("play.example.com:25565"),
      ).toBeInTheDocument()
    },
  )

  it(
    "hides what a subuser was not granted",
    {
      timeout: 60_000,
    },
    async () => {
      openServer(subuser, {
        full_access: false,
        permissions: [
          "websocket.connect",
          "control.start",
          "allocation.read",
          "file.read",
        ],
      })

      expect(
        await screen.findByRole("heading", { name: "Console" }, SLOW),
      ).toBeInTheDocument()
      expect(
        screen.getAllByRole("button", { name: "Start" }).length,
      ).toBeGreaterThan(0)
      for (const action of ["Stop", "Restart", "Kill", "Delete"]) {
        expect(screen.queryByRole("button", { name: action })).toBeNull()
      }
      const nav = await screen.findByRole("navigation", { name: "Server" })
      for (const label of [
        "Schedules",
        "Databases",
        "Volumes & Disks",
        "Startup",
        "Access Control",
        "Server settings",
        "Firewall",
        "Allocations",
      ]) {
        expect(
          within(nav).queryByRole("link", { name: label }),
        ).not.toBeInTheDocument()
      }
      expect(
        within(nav).getByRole("link", { name: "Network" }),
      ).toBeInTheDocument()
      expect(
        within(nav).getByRole("link", { name: "Files" }),
      ).toBeInTheDocument()

      await userEvent.click(within(nav).getByRole("link", { name: "Network" }))
      expect(await screen.findByText("203.0.113.10:25565")).toBeInTheDocument()
      expect(
        screen.queryByRole("button", { name: "Add allocation" }),
      ).toBeNull()
      expect(
        screen.queryByRole("button", {
          name: "Actions for 203.0.113.10:25565",
        }),
      ).toBeNull()
      expect(screen.queryByRole("group", { name: "Firewall mode" })).toBeNull()
      expect(
        panel.calls.some(
          (call) =>
            new URL(call.url).pathname ===
            `/api/v1/servers/${server.id}/firewall`,
        ),
      ).toBe(false)
    },
  )

  it(
    "shows the webhooks card in Server Settings for an administrator",
    {
      timeout: 60_000,
    },
    async () => {
      openServer(admin, { full_access: true, permissions: [] })

      expect(
        await screen.findByRole("heading", { name: "Console" }, SLOW),
      ).toBeInTheDocument()
      const nav = await screen.findByRole("navigation", { name: "Server" })
      for (const label of ["Volumes & Disks", "Network"]) {
        expect(
          within(nav).getByRole("link", { name: label }),
        ).toBeInTheDocument()
      }
      for (const label of [
        "Firewall",
        "Allocations",
        "Transfers",
        "Webhooks",
        "Notifications",
        "Mounts",
      ]) {
        expect(
          within(nav).queryByRole("link", { name: label }),
        ).not.toBeInTheDocument()
      }

      await userEvent.click(
        within(nav).getByRole("link", { name: "Server settings" }),
      )
      expect(
        await screen.findByRole("heading", { name: "Notifications" }),
      ).toBeInTheDocument()
      expect(screen.getByText("To be constructed")).toBeInTheDocument()
      expect(
        screen.queryByRole("button", { name: "Create webhook" }),
      ).not.toBeInTheDocument()
    },
  )

  it(
    "omits the port from an allocation whose port display is disabled",
    {
      timeout: 60_000,
    },
    async () => {
      panel.on(`GET /api/v1/servers/${server.id}/allocations`, () =>
        json(
          page([
            {
              ...allocation,
              address: "203.0.113.10",
              show_port: false,
            },
          ]),
        ),
      )
      openServer(
        owner,
        { full_access: true, permissions: [] },
        `/servers/${server.id}/network`,
      )

      expect(
        (await screen.findAllByText("203.0.113.10")).length,
      ).toBeGreaterThan(0)
      expect(screen.queryByText("203.0.113.10:25565")).toBeNull()
    },
  )

  it(
    "reads the server audit feed on the Activity Log page",
    {
      timeout: 60_000,
    },
    async () => {
      panel.on(`GET /api/v1/servers/${server.id}/audit-logs`, () =>
        json({ data: [activity], meta: { next_cursor: null } }),
      )
      openServer(
        owner,
        { full_access: true, permissions: [] },
        `/servers/${server.id}/activity`,
      )

      expect(
        await screen.findByRole(
          "heading",
          { name: "Activity Log", level: 1 },
          SLOW,
        ),
      ).toBeInTheDocument()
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
})
