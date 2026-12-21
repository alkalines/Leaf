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
  observed_at: "2026-12-21T10:00:00Z",
  age_seconds: 10,
  stale: false,
  capabilities: [],
  config: null,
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
  panel.on(`GET /api/v1/nodes/${node.id}/observed-state`, () =>
    json({ observed_state: null }),
  )
  panel.on(`GET /api/v1/nodes/${node.id}/config-status`, () =>
    json({ revisions: [] }),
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

  it(
    "shows observation age, staleness, capability readiness, applied configuration, data roots, and observed instances",
    {
      timeout: 90_000,
    },
    async () => {
      panel.on("GET /api/v1/users/me", () => json(rootAdmin))
      panel.on(`GET /api/v1/nodes/${node.id}`, () =>
        json({
          ...node,
          status: "offline",
          stale: true,
          age_seconds: 400,
        }),
      )
      panel.on(`GET /api/v1/nodes/${node.id}/observed-state`, () =>
        json({
          observed_state: {
            boot_id: "boot-7",
            revision: 12,
            observed_at: "2026-12-21T09:53:20Z",
            age_seconds: 400,
            stale: true,
            health: {
              state: "degraded",
              reason: "one provider is unavailable",
            },
            software_versions: { agent: "0.2.0" },
            capabilities: [
              {
                scope: "node",
                operation: "system_info",
                state: "ready",
                reason: null,
              },
              {
                scope: "node",
                operation: "firewall",
                state: "unavailable",
                reason: "nft is absent",
              },
              {
                scope: "vm",
                operation: "instance_create",
                state: "unsupported",
                reason: null,
              },
            ],
            data_roots: [
              {
                name: "volumes",
                available: true,
                writable: true,
                capacity_bytes: 1_000_000,
                free_bytes: 400_000,
                reason: null,
              },
              {
                name: "backups",
                available: false,
                writable: false,
                capacity_bytes: 0,
                free_bytes: 0,
                reason: "mount is missing",
              },
            ],
            firewall: { state: "unavailable", reason: "nft is absent" },
            applied_config: {
              revision: 3,
              digest: "digest-3",
              status: "degraded",
              reason: "network degraded",
            },
            instances: [
              {
                provider_id: "vm-1",
                kind: "vm",
                lifecycle: "creating",
                operation_id: "op-1",
                progress: 40,
                step: "pulling image",
                updated_at: "2026-12-21T09:53:20Z",
              },
              {
                provider_id: "ct-1",
                kind: "container",
                lifecycle: "running",
                operation_id: null,
                progress: null,
                step: null,
                updated_at: "2026-12-21T09:53:20Z",
              },
            ],
          },
        }),
      )
      panel.on(`GET /api/v1/nodes/${node.id}/config-status`, () =>
        json({
          latest_revision: 5,
          latest_digest: "digest-5",
          status: "restart_required",
          reason: "pools[0].driver requires a restart",
          applied_revision: 4,
          last_error: "pools[0].driver requires a restart",
          revisions: [],
        }),
      )

      renderApp(`/admin/nodes/${node.id}`)

      expect(
        await screen.findByRole("heading", { name: "alpha" }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("offline")).toBeInTheDocument()
      expect(screen.getByText("Stale")).toBeInTheDocument()
      expect(screen.getByText("6 minutes ago")).toBeInTheDocument()

      expect(
        await screen.findByText("one provider is unavailable"),
      ).toBeInTheDocument()
      expect(screen.getByText("network degraded")).toBeInTheDocument()
      expect(screen.getByText("Degraded · revision 3")).toBeInTheDocument()
      expect(screen.getAllByText("nft is absent")).not.toHaveLength(0)

      expect(await screen.findByText("system_info")).toBeInTheDocument()
      expect(screen.getByText("instance_create")).toBeInTheDocument()
      expect(screen.getByText("unsupported")).toBeInTheDocument()

      expect(await screen.findByText("volumes")).toBeInTheDocument()
      expect(screen.getByText("backups")).toBeInTheDocument()
      expect(screen.getByText("mount is missing")).toBeInTheDocument()
      expect(
        screen.getByText("400000 free of 1000000 bytes"),
      ).toBeInTheDocument()

      expect(await screen.findByText("vm-1")).toBeInTheDocument()
      expect(screen.getByText("ct-1")).toBeInTheDocument()
      expect(screen.getByText("creating")).toBeInTheDocument()
      expect(screen.getByText("pulling image (40%)")).toBeInTheDocument()

      expect(await screen.findByText("Restart required")).toBeInTheDocument()
      expect(screen.getByText("5 (applied 4)")).toBeInTheDocument()
      expect(
        screen.getByText("pools[0].driver requires a restart"),
      ).toBeInTheDocument()
    },
  )
})
