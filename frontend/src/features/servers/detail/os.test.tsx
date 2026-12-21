import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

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

type ServerFixture = {
  id: string
  status: string
  kind: string
  [key: string]: unknown
}
const template = {
  id: "6a1c1f1e-0000-4000-8000-0000000000t1",
  name: "images:ubuntu/24.04",
  kind: "vm",
  enabled: true,
  available: true,
  description: "",
  distribution: "Ubuntu",
  version: "24.04",
  architecture: "x86_64",
  format: "qcow2",
  status: "ready",
  media_group: null,
  download_mode: "dynamic",
}

const server = (status: string, kind = "vm"): ServerFixture => ({
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  name: "web-1",
  kind,
  cores: 2,
  memory_mb: 1024,
  disk_gb: 10,
  image: "images:ubuntu/24.04",
  node_id: node.id,
  owner_id: admin.id,
  owner_type: "user",
  organization_id: null,
  status,
  error_reason: null,
  hostname: null,
  template_id: template.id,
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
  reinstall_count: 2,
  reinstall_limit: 5,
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

function mockServer(view: ServerFixture) {
  panel.on("GET /api/v1/users/me", () => json(admin))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/servers/${view.id}`, () => json(view))
  panel.on(`GET /api/v1/servers/${view.id}/access`, () =>
    json({ full_access: true, permissions: [] }),
  )
  panel.on(`GET /api/v1/servers/${view.id}/addresses`, () => json(page([])))
  panel.on(`GET /api/v1/servers/${view.id}/allocations`, () => json(page([])))
  panel.on(`GET /api/v1/servers/${view.id}/power-actions`, () => json(page([])))
  panel.on(`GET /api/v1/servers/${view.id}/resources`, () =>
    json({
      cpu_centi: 2500,
      memory_used_mb: 256,
      memory_limit_mb: 1024,
      memory_limit_display: "1 GiB",
      disk_used_gb: 2,
      rx_bytes: 1024,
      tx_bytes: 2048,
      guest_ip: "10.210.0.149",
    }),
  )
  panel.on(`GET /api/v1/servers/${view.id}/sftp/credentials`, () => json(null))
  panel.on(`GET /api/v1/servers/${view.id}/mounts`, () => json(page([])))
  panel.on("GET /api/v1/webhooks", () => json(page([])))
  panel.on("GET /api/v1/templates", () => json(page([template])))
}

beforeEach(() => {
  panel = installPanel()
})

describe("the Operating system page", () => {
  it("shows the current operating system and reinstall count", async () => {
    const vm = server("running")
    mockServer(vm)

    renderApp(`/servers/${vm.id}/os`)

    expect(
      await screen.findByRole("heading", { name: "Operating system" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("Ubuntu 24.04")).toBeInTheDocument()
    expect(screen.getByText("2 / 5")).toBeInTheDocument()
  })

  it("reinstalls the operating system after confirmation", async () => {
    const vm = server("running")
    mockServer(vm)
    let body: Record<string, unknown> = {}
    panel.on(`POST /api/v1/servers/${vm.id}/rebuild`, async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json({ ...vm, status: "rebuilding" }, 202)
    })

    renderApp(`/servers/${vm.id}/os`)

    await screen.findByRole("heading", { name: "Operating system" })
    await userEvent.click(screen.getByLabelText("Operating system"))
    await userEvent.click(
      await screen.findByRole("option", { name: "images:ubuntu/24.04" }),
    )
    await userEvent.type(screen.getByLabelText("Root password"), "Long-enough1")
    await userEvent.click(screen.getByRole("button", { name: "Reinstall OS" }))

    const confirm = await screen.findByRole("alertdialog")
    expect(confirm).toHaveTextContent("images:ubuntu/24.04")
    await userEvent.click(
      within(confirm).getByRole("button", { name: "Reinstall" }),
    )

    await waitFor(() => {
      expect(body).toEqual({
        template: "images:ubuntu/24.04",
        root_password: "Long-enough1",
      })
    })
  })

  it("changes the root password of a running VM", async () => {
    const vm = server("running")
    mockServer(vm)
    let body: Record<string, unknown> = {}
    panel.on(`PUT /api/v1/servers/${vm.id}/root-password`, async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json(vm)
    })

    renderApp(`/servers/${vm.id}/os`)

    await screen.findByRole("heading", { name: "Operating system" })
    await userEvent.type(
      screen.getByLabelText("New root password"),
      "New-pass-123",
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Change root password" }),
    )

    await waitFor(() => {
      expect(body).toEqual({ root_password: "New-pass-123" })
    })
  })

  it("disables the root password change on a stopped VM", async () => {
    const vm = server("stopped")
    mockServer(vm)

    renderApp(`/servers/${vm.id}/os`)

    await screen.findByRole("heading", { name: "Operating system" })
    expect(
      screen.getByRole("button", { name: "Change root password" }),
    ).toBeDisabled()
    expect(
      screen.getByText("Start the server to change the root password."),
    ).toBeInTheDocument()
  })

  it("returns a container from the Operating system route to Console", async () => {
    const container = server("running", "container")
    mockServer(container)

    renderApp(`/servers/${container.id}/os`)

    expect(
      await screen.findByRole("heading", { name: "Console" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Operating system" }),
    ).not.toBeInTheDocument()
  })
})
