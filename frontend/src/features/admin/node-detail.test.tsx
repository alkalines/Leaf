import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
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
      ip_addresses: ["203.0.113.5", "10.0.0.5", "fe80::1"],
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

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("Reachable")).toBeInTheDocument()
      expect(screen.getByText("WebSocket connected")).toBeInTheDocument()
      expect(await screen.findByText("1.4.0")).toBeInTheDocument()
      expect(await screen.findByText("203.0.113.10:27015")).toBeInTheDocument()
      expect(
        await screen.findByRole("button", { name: "Rotate credential" }),
      ).toBeInTheDocument()
      expect(
        screen.getByRole("button", { name: "Add allocation" }),
      ).toBeInTheDocument()
      expect(
        await screen.findByRole("button", { name: "Apply power action" }),
      ).toBeInTheDocument()
      expect(
        await screen.findByLabelText("Select game-server"),
      ).toBeInTheDocument()

      expect(screen.getByText("203.0.113.5")).toBeInTheDocument()
      expect(screen.queryByText(/fe80::1/)).not.toBeInTheDocument()
      await userEvent.click(screen.getByRole("button", { name: "2 more" }))
      expect(screen.getByText(/fe80::1/)).toBeInTheDocument()

      expect(screen.queryByText("Log lines")).not.toBeInTheDocument()
      await userEvent.click(
        screen.getByRole("button", { name: "Collect diagnostics" }),
      )
      expect(await screen.findByText("agent started")).toBeInTheDocument()
      expect(screen.getByText("Log lines")).toBeInTheDocument()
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
        "Rotate credential",
        "Enrollment token",
        "Deployment command",
        "Add allocation",
        "Add block",
        "Remove",
        "Apply power action",
      ]) {
        expect(screen.queryByRole("button", { name })).toBeNull()
      }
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
})
