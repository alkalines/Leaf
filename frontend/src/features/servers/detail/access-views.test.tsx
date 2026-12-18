import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { AllocationView, ServerView, UserView } from "@/client"
import { buildServerAccess } from "@/features/servers/access"
import { visibleServerTabs } from "@/features/servers/detail/tabs"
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

function openServer(viewer: UserView, access: unknown) {
  panel.on("GET /api/v1/users/me", () => json(viewer))
  panel.on(`GET /api/v1/servers/${server.id}/access`, () => json(access))
  renderApp(`/servers/${server.id}`)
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
  panel.on(`GET /api/v1/servers/${server.id}/allocations`, () =>
    json(page([allocation])),
  )
})

describe("which server tabs a caller may open", () => {
  const noAdmin = {
    canAdmin: false,
    canUpdateServers: false,
    canManageBackups: false,
    canWebhooks: false,
  }

  it("lists a tab only when the caller holds a permission its reads need", () => {
    const tabs = visibleServerTabs(
      buildServerAccess(false, ["websocket.connect", "backup.read"]),
      noAdmin,
    )

    expect(tabs.has("backups")).toBe(true)
    expect(tabs.has("console")).toBe(true)
    expect(tabs.has("schedules")).toBe(false)
    expect(tabs.has("settings")).toBe(false)
    expect(tabs.has("lifecycle")).toBe(false)
  })

  it("gives the owner every server tab but keeps administrator-only tabs closed", () => {
    const tabs = visibleServerTabs(buildServerAccess(true, []), noAdmin)

    expect(tabs.has("lifecycle")).toBe(true)
    expect(tabs.has("allocations")).toBe(true)
    expect(tabs.has("settings")).toBe(true)
    expect(tabs.has("transfers")).toBe(false)
    expect(tabs.has("webhooks")).toBe(false)
  })

  it("opens transfers and webhooks for an administrator", () => {
    const tabs = visibleServerTabs(buildServerAccess(true, []), {
      canAdmin: true,
      canUpdateServers: true,
      canManageBackups: true,
      canWebhooks: true,
    })

    expect(tabs.has("transfers")).toBe(true)
    expect(tabs.has("webhooks")).toBe(true)
  })
})

describe("the server detail for each kind of caller", () => {
  it("shows the owner every control, and no administrator-only tab", {
    timeout: 60_000,
  }, async () => {
    openServer(owner, { full_access: true, permissions: [] })

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    for (const action of ["start", "stop", "restart", "kill", "Delete"]) {
      expect(screen.getByRole("button", { name: action })).toBeInTheDocument()
    }
    expect(screen.getByRole("tab", { name: "Lifecycle" })).toBeInTheDocument()
    expect(screen.getByRole("tab", { name: "Allocations" })).toBeInTheDocument()
    expect(screen.queryByRole("tab", { name: "Transfers" })).toBeNull()
    expect(screen.queryByRole("tab", { name: "Webhooks" })).toBeNull()

    await userEvent.click(screen.getByRole("tab", { name: "Allocations" }))
    expect(await screen.findByText("203.0.113.10:25565")).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Add allocation" }),
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Release" })).toBeInTheDocument()
  })

  it("hides what a subuser was not granted", {
    timeout: 60_000,
  }, async () => {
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
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "start" })).toBeInTheDocument()
    for (const action of ["stop", "restart", "kill", "Delete"]) {
      expect(screen.queryByRole("button", { name: action })).toBeNull()
    }
    for (const tab of [
      "Backups",
      "Lifecycle",
      "Volumes",
      "Subusers",
      "Schedules",
      "Databases",
      "Settings",
      "Transfers",
      "Webhooks",
    ]) {
      expect(screen.queryByRole("tab", { name: tab })).toBeNull()
    }
    expect(screen.getByRole("tab", { name: "Allocations" })).toBeInTheDocument()
    expect(screen.getByRole("tab", { name: "Tools" })).toBeInTheDocument()

    await userEvent.click(screen.getByRole("tab", { name: "Allocations" }))
    expect(await screen.findByText("203.0.113.10:25565")).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Add allocation" })).toBeNull()
    expect(screen.queryByRole("button", { name: "Release" })).toBeNull()
    expect(screen.queryByRole("button", { name: "Make primary" })).toBeNull()
  })

  it("gives an administrator the transfers, settings, and webhooks tabs", {
    timeout: 60_000,
  }, async () => {
    openServer(admin, { full_access: true, permissions: [] })

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    for (const tab of ["Transfers", "Settings", "Webhooks", "Allocations"]) {
      expect(screen.getByRole("tab", { name: tab })).toBeInTheDocument()
    }

    await userEvent.click(screen.getByRole("tab", { name: "Settings" }))
    expect(
      await screen.findByRole("button", { name: "Save limits" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Show install logs" }),
    ).toBeInTheDocument()
  })

  it("shows the owner's settings without the administrator-only limits", {
    timeout: 60_000,
  }, async () => {
    openServer(owner, { full_access: true, permissions: [] })

    await userEvent.click(
      await screen.findByRole("tab", { name: "Settings" }, SLOW),
    )
    expect(
      await screen.findByRole("button", { name: "Rename" }),
    ).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Save limits" })).toBeNull()
    expect(
      screen.queryByRole("button", { name: "Show install logs" }),
    ).toBeNull()
  })

  it("omits the port from an allocation whose port display is disabled", {
    timeout: 60_000,
  }, async () => {
    panel.on(`GET /api/v1/servers/${server.id}/allocations`, () =>
      json(page([{ ...allocation, show_port: false }])),
    )
    openServer(owner, { full_access: true, permissions: [] })

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("tab", { name: "Allocations" }))

    expect(await screen.findByText("203.0.113.10")).toBeInTheDocument()
    expect(screen.queryByText("203.0.113.10:25565")).toBeNull()
  })

  it("reinstalls a game server without a template or root password", {
    timeout: 90_000,
  }, async () => {
    let reinstalled = false
    panel.on(`POST /api/v1/servers/${server.id}/reinstall`, () => {
      reinstalled = true

      return json({ ...server, status: "installing" }, 202)
    })
    panel.on("GET /api/v1/templates", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )
    panel.on("GET /api/v1/vps-plans", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )
    panel.on("GET /api/v1/nodes/placement", () => json(page([])))
    openServer(owner, { full_access: true, permissions: [] })

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("tab", { name: "Lifecycle" }, SLOW),
    )

    expect(
      await screen.findByRole("button", { name: "Reinstall" }),
    ).toBeInTheDocument()
    expect(document.getElementById("rebuild-password")).toBeNull()
    expect(screen.queryByText("Pick a template")).toBeNull()
    await userEvent.click(screen.getByRole("button", { name: "Reinstall" }))

    await waitFor(() => {
      expect(reinstalled).toBe(true)
    })
  })
})
