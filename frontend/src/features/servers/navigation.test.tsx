import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

let panel: Panel

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
}

const node = {
  id: "6a1c1f1e-0000-4000-8000-00000000000a",
  name: "agent",
  hostname: "127.0.0.1",
  port: 7171,
  location: "e2e",
  status: "online",
  last_seen: "2026-12-15T10:00:00Z",
}

const server = (kind: string, status = "stopped") => ({
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  name: kind === "vm" ? "web-1" : "app-1",
  kind,
  cores: 2,
  memory_mb: 1024,
  disk_gb: 10,
  image: "images:alpine/3.22",
  node_id: node.id,
  owner_id: admin.id,
  owner_type: "user",
  organization_id: null,
  status,
  error_reason: null,
  hostname: null,
  template_id: null,
  iso_id: null,
  plan_id: null,
  notes: "",
  tags: [],
  locked: false,
  rescue_enabled: false,
  self_shutdown: null,
  suspended: false,
  bandwidth_limit_gb: 0,
  bandwidth_used_bytes: 0,
  bandwidth_suspended: false,
  speed_cap_download_mbps: 0,
  speed_cap_upload_mbps: 0,
  speed_cap_interface_mbps: 0,
  reinstall_count: 0,
  reinstall_limit: 0,
  vnc_keymap: "en-us",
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
})

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

const auditEntry = (serverId: string) => ({
  id: "audit-1",
  event_id: "event-1",
  sequence: 1,
  occurred_at: "2026-12-18T10:00:00Z",
  recorded_at: "2026-12-18T10:00:00Z",
  category: "server",
  event: "server.power_requested",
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
  server_id: serverId,
  node_id: node.id,
  subjects: [{ kind: "server", id: serverId, label: "web-1" }],
  source: "panel",
  ip: "203.0.113.1",
  user_agent: "browser/1",
  correlation_id: "corr-1",
  intent_id: null,
  changes: [],
  properties: {},
  prev_hash: null,
  hash: "abc",
})

function mockSettings(serverId: string) {
  panel.on("GET /api/v1/templates", () => json(page([])))
  panel.on("GET /api/v1/vps-plans", () => json(page([])))
  panel.on("GET /api/v1/nodes/placement", () => json([]))
  panel.on("GET /api/v1/isos", () => json(page([])))
  panel.on(`GET /api/v1/servers/${serverId}/volumes`, () => json([]))
  panel.on(`GET /api/v1/servers/${serverId}/disks`, () => json([]))
  panel.on(`GET /api/v1/servers/${serverId}/backups`, () => json([]))
  panel.on("GET /api/v1/backup-destinations", () => json(page([])))
  panel.on(`GET /api/v1/servers/${serverId}/files`, () => json([]))
  panel.on("GET /api/v1/installers", () => json([]))
  panel.on(`GET /api/v1/servers/${serverId}/applications`, () => json([]))
  panel.on(`GET /api/v1/servers/${serverId}/ha`, () => json(null))
  panel.on(`GET /api/v1/servers/${serverId}/vnc/keymap`, () =>
    json({ keymap: "en-us" }),
  )
  panel.on(`GET /api/v1/servers/${serverId}/console-sessions`, () => json([]))
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/users/me", () => json(admin))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
})

describe("the server sidebar", () => {
  it("shows the VM pages, usage tiles, and no global links", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    renderApp(`/servers/${vm.id}`)

    const nav = await screen.findByRole("navigation", { name: "Server" })
    for (const label of [
      "Console",
      "Monitoring",
      "Activity Log",
      "Firewall",
      "Access Control",
      "Server settings",
      "Rescue",
    ]) {
      expect(within(nav).getByRole("link", { name: label })).toBeInTheDocument()
    }
    expect(
      within(nav).queryByRole("link", { name: "Containers" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("link", { name: /^Servers$/ }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("link", { name: /^Settings$/ }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole("link", { name: "Back to servers" }),
    ).toHaveAttribute("href", "/servers/vms")

    const usage = screen.getByLabelText("Server usage")
    for (const label of ["CPU", "RAM", "Disk", "Network"]) {
      expect(within(usage).getByText(label)).toBeInTheDocument()
    }
    for (const key of ["cpu", "memory", "disk", "network"]) {
      expect(
        within(usage).getByTestId(`usage-${key}-value`).textContent,
      ).toMatch(/\d/)
    }
  })

  it("shows the container pages without Containers or Rescue", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))

    renderApp(`/servers/${container.id}`)

    const nav = await screen.findByRole("navigation", { name: "Server" })
    expect(
      within(nav).getByRole("link", { name: "Monitoring" }),
    ).toHaveAttribute("href", `/servers/${container.id}/monitoring`)
    expect(
      within(nav).queryByRole("link", { name: "Containers" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Rescue" }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole("link", { name: "Back to servers" }),
    ).toHaveAttribute("href", "/servers/containers")
  })

  it("shares the live usage values with the Monitoring page", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    renderApp(`/servers/${vm.id}`)

    const sidebarCpu = (await screen.findByTestId("usage-cpu-value"))
      .textContent
    await userEvent.click(
      await screen.findByRole("link", { name: "Monitoring" }),
    )

    expect(await screen.findByTestId("monitoring-cpu-value")).toHaveTextContent(
      sidebarCpu ?? "",
    )
  })

  it("renders server pages at their own routes without tabs", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/firewall`, () => json({ rules: [] }))

    renderApp(`/servers/${vm.id}/firewall`)

    expect(
      await screen.findByRole("heading", { name: "Firewall" }),
    ).toBeInTheDocument()
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
  })

  it("reads the server activity feed on the Activity Log page", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/audit-logs`, () =>
      json({ data: [auditEntry(vm.id)], meta: { next_cursor: null } }),
    )

    renderApp(`/servers/${vm.id}/activity`)

    expect(
      await screen.findByText("server.power_requested"),
    ).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname === `/api/v1/servers/${vm.id}/audit-logs`,
      ),
    ).toBe(true)
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
  })

  it("labels the subuser page Access Control", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/subusers`, () => json(page([])))

    renderApp(`/servers/${vm.id}/access-control`)

    expect(
      await screen.findByRole("heading", { name: "Access Control" }),
    ).toBeInTheDocument()
  })

  it("returns a wrong-kind page to the server Console", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))

    renderApp(`/servers/${container.id}/rescue`)

    expect(
      await screen.findByRole("heading", { name: "Console" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Rescue mode" }),
    ).not.toBeInTheDocument()
  })
})

describe("the Monitoring page", () => {
  it("stacks the usage charts and switches the selected range", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    renderApp(`/servers/${vm.id}/monitoring`)

    expect(
      await screen.findByRole("heading", { name: "Monitoring" }),
    ).toBeInTheDocument()
    const main = screen.getByRole("main")
    for (const title of ["CPU", "RAM", "Disk usage", "Network"]) {
      expect(within(main).getByText(title)).toBeInTheDocument()
    }
    for (const label of [
      "Monthly Average",
      "Weekly Average",
      "Hourly Average",
      "Minute Average",
      "Second live view",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeInTheDocument()
    }
    expect(
      screen.getByRole("button", { name: "Hourly Average" }),
    ).toHaveAttribute("aria-pressed", "true")

    await userEvent.click(
      screen.getByRole("button", { name: "Second live view" }),
    )

    expect(
      screen.getByRole("button", { name: "Second live view" }),
    ).toHaveAttribute("aria-pressed", "true")
    expect(
      screen.getByRole("button", { name: "Hourly Average" }),
    ).toHaveAttribute("aria-pressed", "false")
  })
})

describe("the server settings page", () => {
  it("stacks the VM sections without tabs", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    mockSettings(vm.id)

    renderApp(`/servers/${vm.id}/settings`)

    for (const title of [
      "Identity",
      "Reinstall OS",
      "Volumes",
      "Backups",
      "Files",
      "Advanced configuration",
      "High availability",
      "VNC keymap",
    ]) {
      expect(
        await screen.findByRole("heading", { name: title }),
      ).toBeInTheDocument()
    }
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
  })

  it("omits the VM sections for a container", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))
    mockSettings(container.id)

    renderApp(`/servers/${container.id}/settings`)

    expect(
      await screen.findByRole("heading", { name: "Identity" }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(
        screen.queryByRole("heading", { name: "Advanced configuration" }),
      ).not.toBeInTheDocument()
    })
    expect(
      screen.queryByRole("heading", { name: "VNC keymap" }),
    ).not.toBeInTheDocument()
  })
})
