import { screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  FileEntryView,
  PublicBrandingView,
  ServerView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

/// The server detail files tab: the file browser lives on its own tab while
/// the tools tab keeps the terminal, SFTP, and installers.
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
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  name: "game-server",
  kind: "game",
  status: "running",
  owner_id: admin.id,
  owner_type: "user",
  short_id: "game0001",
  skip_install_scripts: false,
  installed: true,
  docker_labels: {},
  node_id: "node-1",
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
    boot_order: ["disk"],
    cpu_mode: "host",
    cpu_pinning: [],
    cpu_topology: null,
    disk_cache: "none",
    io_mode: "threads",
    iops_limit: null,
    disk_bandwidth_limit_mbps: null,
    memory_overcommit_percent: 100,
    mac_anti_spoofing: false,
    numa: false,
    numa_node: null,
  },
} satisfies ServerView

const file = {
  path: "/server.properties",
  name: "server.properties",
  kind: "file",
  is_dir: false,
  size_bytes: 64,
  permissions: "0644",
  modified_at_unix_ms: 0,
  editable: true,
} satisfies FileEntryView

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
})

describe("the server detail files tab", () => {
  it("lists the server files on the files tab and keeps the tools tab", {
    timeout: 180_000,
  }, async () => {
    panel.on(`GET /api/v1/servers/${server.id}/files`, () => json(page([file])))

    renderApp(`/servers/${server.id}`)

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole("tab", { name: "Files" }))
    expect(await screen.findByText("/server.properties")).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Upload file" }),
    ).toBeInTheDocument()
    expect(screen.getByRole("tab", { name: "Tools" })).toBeInTheDocument()
  })
})
