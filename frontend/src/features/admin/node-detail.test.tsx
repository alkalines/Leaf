import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { NodeView, UserView } from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The node detail screen for administrators with different permissions.
let panel: Panel

const SLOW = { timeout: 60_000 }

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

function administrator(permissions: string[]): UserView {
  return {
    id: "6a1c1f1e-0000-4000-8000-000000000001",
    email: "admin@example.com",
    is_admin: true,
    two_factor_active: false,
    roles: [],
    permissions,
    email_verified: true,
    externally_managed: false,
  }
}

const rootAdmin = {
  ...administrator(["root admin"]),
  roles: ["Root Admin"],
}

const node = {
  id: "node-1",
  name: "alpha",
  hostname: "alpha.example.com",
  port: 8443,
  location: "fra1",
  kinds: ["container"],
  status: "online",
  last_seen: null,
  scheme: "https",
  behind_proxy: false,
  public: true,
  tags: [],
  base_directory: "/var/lib/leaf",
  daemon_connect_port: 8443,
  daemon_listen_port: 8443,
  daemon_sftp_port: 2022,
  upload_size_bytes: 100,
  cpu_cores: 8,
  cpu_overallocate_percent: 0,
  memory_total_mb: 16384,
  memory_overallocate_percent: -1,
  disk_total_gb: 500,
  disk_overallocate_percent: 10,
  allocated_cpu_cores: 2,
  allocated_memory_mb: 1024,
  allocated_disk_gb: 10,
  software_versions: { agent: "1.4.0" },
  allowed_storage_parents: ["/data", "/mnt"],
  data_endpoint: {
    public_base_url: "https://alpha.example.com:7172",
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
  incus: { pools: [], networks: [], profiles: [] },
  location_inventory: [
    {
      name: "fast",
      kind: "directory",
      path: "/data/fast",
      purpose: "game_data",
      total_bytes: 100 * 1024 ** 3,
      used_bytes: 10 * 1024 ** 3,
      free_bytes: 90 * 1024 ** 3,
    },
  ] as unknown as NodeView["location_inventory"],
  pool_inventory: [] as unknown as NodeView["pool_inventory"],
  reported_instances: [
    {
      provider_id: "vm-1",
      kind: "vm",
      state: "running",
      uptime_seconds: 125,
      rx_bytes: 1024,
      tx_bytes: 2048,
    },
    {
      provider_id: "orphan-1",
      kind: "container",
      state: "starting",
      uptime_seconds: 0,
      rx_bytes: 0,
      tx_bytes: 0,
    },
  ] as unknown as NodeView["reported_instances"],
  storage_locations: [] as unknown as NodeView["storage_locations"],
} satisfies NodeView

const hostedServer = {
  id: "server-1",
  node_id: node.id,
  name: "game-server",
  status: "running",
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
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/nodes/${node.id}`, () => json(node))
  panel.on(`GET /api/v1/nodes/${node.id}/probe`, () =>
    json({ reachable: true, websocket: true }),
  )
  panel.on(`GET /api/v1/nodes/${node.id}/overview`, () =>
    json({
      version: "1.4.0",
      ip_addresses: ["203.0.113.5"],
      supported_kinds: ["container"],
      system_info: {
        os: "Debian",
        kernel: "6.12",
        architecture: "x86_64",
        cpu_model: "EPYC",
        cpu_cores: 8,
        memory_total_mb: 16384,
        disk_total_gb: 500,
        hostname: "alpha",
      },
      utilization: {
        memory_used_mb: 2048,
        memory_total_mb: 16384,
        disk_used_gb: 40,
        disk_total_gb: 500,
        load_centi: 125,
      },
    }),
  )
  panel.on(`GET /api/v1/nodes/${node.id}/configuration`, () =>
    json({
      id: node.id,
      name: node.name,
      hostname: node.hostname,
      port: node.port,
      scheme: "https",
      panel_url: "https://panel.example.com",
      base_directory: "/var/lib/leaf",
      behind_proxy: false,
      public: true,
      tags: [],
      daemon_connect_port: 8443,
      daemon_listen_port: 8443,
      daemon_sftp_port: 2022,
      upload_size_bytes: 100,
      ca_certificate: "pem",
      credential: null,
    }),
  )
  panel.on(`GET /api/v1/nodes/${node.id}/deployment`, () =>
    json({
      command: `uuid: ${node.id}\ntoken_id: ${node.id}\ntoken: leafnode_secret\nremote: https://panel.example.com\n`,
      panel_url: "https://panel.example.com",
      node_id: node.id,
      credential: "leafnode_secret",
      credential_scope: "node",
      credential_expires_at: "never",
      enrollment_token: "",
      enrollment_expires_at: "never",
    }),
  )
  panel.on(`GET /api/v1/nodes/${node.id}/allocations`, () =>
    json(
      page([
        {
          id: "allocation-1",
          node_id: node.id,
          ip: "203.0.113.10",
          address: "203.0.113.10:27015",
          port: 27015,
          alias: null,
          server_id: null,
          show_port: true,
        },
      ]),
    ),
  )
  panel.on(`GET /api/v1/nodes/${node.id}/transfer-batches`, () =>
    json(page([])),
  )
  panel.on("GET /api/v1/admin/servers", () => json(page([hostedServer])))
  panel.on("GET /api/v1/nodes", () => json(page([node])))
  panel.on(`GET /api/v1/nodes/${node.id}/firewall`, () =>
    json({
      node_id: node.id,
      kind: "native",
      supported: true,
      enabled: true,
      rules: [
        {
          action: "allow",
          protocol: "tcp",
          source: "0.0.0.0/0",
          destination: "203.0.113.10",
          ports: "25565",
        },
      ],
    }),
  )
})

describe("the node detail screen", () => {
  it(
    "gives a node administrator the overview, allocations, diagnostics, and bulk actions",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))
      panel.on(`GET /api/v1/nodes/${node.id}/diagnostics`, () =>
        json({
          endpoints: { "/api/system": "ok" },
          log_lines: ["agent started"],
        }),
      )
      const writeText = vi.fn().mockResolvedValue(undefined)
      Object.defineProperty(navigator, "clipboard", {
        value: { writeText },
        configurable: true,
      })

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("Reachable")).toBeInTheDocument()
      expect(screen.getByText("WebSocket connected")).toBeInTheDocument()
      expect(await screen.findByText("1.4.0")).toBeInTheDocument()
      expect(await screen.findByText("203.0.113.10:27015")).toBeInTheDocument()
      expect(
        await screen.findByRole("button", { name: "Rotate token" }),
      ).toBeInTheDocument()
      expect(
        await screen.findByText(/token: leafnode_secret/),
      ).toBeInTheDocument()
      expect(screen.getByText("Node configuration file")).toBeInTheDocument()
      expect(
        screen.getByText(
          "Save this file as /etc/leaf/config.yml on the node, or as data/node-config.yml and run just node-up in the dev stack.",
        ),
      ).toBeInTheDocument()
      expect(
        screen.getByRole("button", { name: "Download config" }),
      ).toBeInTheDocument()
      await userEvent.click(screen.getByRole("button", { name: "Copy config" }))
      expect(writeText).toHaveBeenCalledWith(
        expect.stringContaining("token: leafnode_secret"),
      )
      expect(
        screen.getByRole("button", { name: "Add allocation" }),
      ).toBeInTheDocument()
      expect(
        await screen.findByRole("button", { name: "Apply power action" }),
      ).toBeInTheDocument()
      expect(
        await screen.findByLabelText("Select game-server"),
      ).toBeInTheDocument()

      await userEvent.click(
        screen.getByRole("button", { name: "Collect diagnostics" }),
      )
      expect(await screen.findByText("agent started")).toBeInTheDocument()
    },
  )

  it(
    "hides the controls a read-only node administrator lacks permission for",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () =>
        json(administrator(["node view", "node list", "allocation list"])),
      )

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("203.0.113.10:27015")).toBeInTheDocument()
      expect(await screen.findByText("redacted")).toBeInTheDocument()
      for (const name of [
        "Rotate token",
        "Copy config",
        "Download config",
        "Add allocation",
        "Add block",
        "Remove",
        "Apply power action",
      ]) {
        expect(screen.queryByRole("button", { name })).toBeNull()
      }
      expect(screen.queryByText("Node configuration file")).toBeNull()
      expect(
        within(screen.getByRole("main")).queryByRole("heading", {
          name: "Servers",
        }),
      ).toBeNull()
      expect(
        screen.getByRole("button", { name: "Collect diagnostics" }),
      ).toBeInTheDocument()
    },
  )

  it(
    "collects allocation ports as chips and submits every port entry",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))
      let body: unknown = null
      panel.on(
        `POST /api/v1/nodes/${node.id}/allocations/bulk`,
        async (request) => {
          body = await request.json()

          return json([], 201)
        },
      )

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      await userEvent.click(
        screen.getByRole("button", { name: "Add allocation" }),
      )
      const sheet = await screen.findByRole("dialog")
      await userEvent.type(
        within(sheet).getByLabelText("IP address"),
        "203.0.113.10",
      )
      const ports = within(sheet).getByLabelText("Port")
      await userEvent.type(ports, "25565{Enter}")
      await userEvent.type(ports, "25565+5{Enter}")
      await userEvent.type(ports, "25565-25576{Enter}")
      expect(within(sheet).getByText("25565")).toBeInTheDocument()
      expect(within(sheet).getByText("25565+5")).toBeInTheDocument()
      expect(within(sheet).getByText("25565-25576")).toBeInTheDocument()
      await userEvent.type(within(sheet).getByLabelText("Alias"), "game")
      await userEvent.click(
        within(sheet).getByRole("button", { name: "Add allocation" }),
      )

      await waitFor(() => expect(body).not.toBeNull())
      expect(body).toEqual({
        address: "203.0.113.10",
        ports: ["25565", "25565+5", "25565-25576"],
        alias: "game",
      })
    },
  )

  it(
    "hides the port on an allocation whose port display is disabled",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))
      panel.on(`GET /api/v1/nodes/${node.id}/allocations`, () =>
        json(
          page([
            {
              id: "allocation-1",
              node_id: node.id,
              ip: "203.0.113.10",
              address: "203.0.113.10",
              port: 27015,
              alias: null,
              server_id: null,
              show_port: false,
            },
          ]),
        ),
      )

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("203.0.113.10")).toBeInTheDocument()
      expect(screen.queryByText("203.0.113.10:27015")).toBeNull()
    },
  )

  it(
    "shows the instances the node reports, including unmanaged ones",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("vm-1")).toBeInTheDocument()
      expect(screen.getByText("orphan-1")).toBeInTheDocument()
      expect(screen.getByText("starting")).toBeInTheDocument()
    },
  )

  it(
    "shows the storage locations with capacity and usage",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("fast")).toBeInTheDocument()
      expect(screen.getByText("/data/fast")).toBeInTheDocument()
      expect(screen.getByText("10.0 GiB of 100.0 GiB")).toBeInTheDocument()
    },
  )

  it(
    "shows the node firewall state and rules",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      const firewallSection = (
        await screen.findByRole("heading", { name: "Firewall" })
      ).closest("section")
      expect(firewallSection).not.toBeNull()
      expect(
        within(firewallSection as HTMLElement).getByText("native"),
      ).toBeInTheDocument()
      expect(
        within(firewallSection as HTMLElement).getByText("Enabled"),
      ).toBeInTheDocument()
      expect(await screen.findByText("25565")).toBeInTheDocument()
    },
  )
})
