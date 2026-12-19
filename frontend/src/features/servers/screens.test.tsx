import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The server list, the creation dialog, and the detail screen.
let panel: ReturnType<typeof installPanel>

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

const server = (status: string) => ({
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  name: "e2e-server",
  kind: "container",
  cores: 2,
  memory_mb: 1024,
  disk_gb: 10,
  image: "images:alpine/3.22",
  node_id: node.id,
  owner_id: admin.id,
  status,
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

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
})

describe("the server list", () => {
  it("creates a server and follows it from provisioning to running", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )

    // The first read is empty; after the creation the list reports the server
    // as provisioning, then as running, which is what the worker does.
    let reads = 0
    panel.on("GET /api/v1/servers", () => {
      reads += 1

      if (reads === 1) {
        return json(page([]))
      }

      return json(page([server(reads === 2 ? "provisioning" : "running")]))
    })
    panel.on("POST /api/v1/servers", () => json(server("provisioning"), 202))

    renderApp("/servers")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )
    await userEvent.type(screen.getByLabelText("Name"), "e2e-server")
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    // The interface never guesses the state: both values it shows came from the
    // API, and the second arrives without a manual refresh.
    await waitFor(() => {
      expect(screen.getByText("running")).toBeInTheDocument()
    })
  })

  it("surfaces the API refusal instead of pretending the creation worked", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("POST /api/v1/servers", () => problem(422, "the node is offline"))

    renderApp("/servers")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )
    await userEvent.type(screen.getByLabelText("Name"), "e2e-server")
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the node is offline",
    )
  })
})

describe("the server detail", () => {
  it("shows the specification and offers every power action", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${server("running").id}`, () =>
      json(server("running")),
    )
    panel.on(`GET /api/v1/servers/${server("running").id}/power-actions`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/servers/${server("running").id}/access`, () =>
      json({ full_access: true, permissions: [] }),
    )

    renderApp(`/servers/${server("running").id}`)

    expect(
      await screen.findByText("e2e-server", {}, { timeout: 5_000 }),
    ).toBeInTheDocument()
    expect(screen.getByText("running")).toBeInTheDocument()

    for (const action of ["start", "stop", "restart", "kill"]) {
      expect(screen.getByRole("button", { name: action })).toBeInTheDocument()
    }
  })

  it("attaches the noVNC console for a virtual machine", async () => {
    const vm = { ...server("running"), kind: "vm" }
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/power-actions`, () => json(page([])))
    panel.on(`GET /api/v1/servers/${vm.id}/access`, () =>
      json({ full_access: true, permissions: [] }),
    )
    panel.on(`POST /api/v1/servers/${vm.id}/vnc/sessions`, () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "en-us",
      }),
    )

    renderApp(`/servers/${vm.id}`)

    await userEvent.click(await screen.findByRole("tab", { name: "Console" }))

    expect(await screen.findByTestId("vnc-console")).toBeInTheDocument()
  })

  it("asks to start a stopped server before attaching a console", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${server("stopped").id}`, () =>
      json(server("stopped")),
    )
    panel.on(`GET /api/v1/servers/${server("stopped").id}/power-actions`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/servers/${server("stopped").id}/access`, () =>
      json({ full_access: true, permissions: [] }),
    )

    renderApp(`/servers/${server("stopped").id}`)

    await userEvent.click(await screen.findByRole("tab", { name: "Console" }))

    expect(
      await screen.findByText(/Start the server to attach a console/),
    ).toBeInTheDocument()
  })
})
