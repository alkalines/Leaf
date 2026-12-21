import { cleanup, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"
import { FakeSocket } from "@/test/socket"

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
  server_id: serverId,
  node_id: null,
  subjects: [{ kind: "server", id: serverId, label: "web-1" }],
  changes: [],
  properties: {},
  ip: "203.0.113.1",
  user_agent: null,
  correlation_id: "c1",
  intent_id: null,
  source: "panel",
  prev_hash: null,
  hash: "abc123",
})

afterEach(() => {
  vi.useRealTimers()
})

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/users/me", () => json(admin))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/servers/${server("vm").id}/addresses`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server("vm").id}/allocations`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server("vm").id}/power-actions`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server("vm").id}/access`, () =>
    json({ full_access: true, permissions: [] }),
  )
  panel.on(`GET /api/v1/servers/${server("vm").id}/sftp/credentials`, () =>
    json(null),
  )
  panel.on(`GET /api/v1/servers/${server("vm").id}/mounts`, () =>
    json(page([])),
  )
  panel.on("GET /api/v1/webhooks", () => json(page([])))
})

describe("the server sidebar", () => {
  it("shows the VM pages and no global links", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    renderApp(`/servers/${vm.id}`)

    const nav = await screen.findByRole("navigation", { name: "Server" })
    for (const label of [
      "Console",
      "Monitoring",
      "Activity Log",
      "Access Control",
      "Files",
      "Schedules",
      "Volumes & Disks",
      "Backups",
      "Operating system",
      "Server settings",
      "Rescue",
    ]) {
      expect(within(nav).getByRole("link", { name: label })).toBeInTheDocument()
    }
    for (const label of [
      "Network",
      "Databases",
      "Startup",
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

    const sidebar = screen.getByRole("complementary")
    expect(within(sidebar).queryByText(vm.name)).not.toBeInTheDocument()
    expect(
      within(sidebar).queryByRole("group", { name: "Power actions" }),
    ).not.toBeInTheDocument()
    expect(
      within(sidebar).queryByLabelText("Server usage"),
    ).not.toBeInTheDocument()
  })

  it("shows the container pages without Containers or Rescue", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))

    renderApp(`/servers/${container.id}`)

    const nav = await screen.findByRole("navigation", { name: "Server" })
    expect(
      within(nav).getByRole("link", { name: "Monitoring" }),
    ).toHaveAttribute("href", `/servers/${container.id}/monitoring`)
    expect(within(nav).getByRole("link", { name: "Files" })).toHaveAttribute(
      "href",
      `/servers/${container.id}/files`,
    )
    expect(
      within(nav).getByRole("link", { name: "Volumes & Disks" }),
    ).toHaveAttribute("href", `/servers/${container.id}/storage`)
    expect(within(nav).getByRole("link", { name: "Backups" })).toHaveAttribute(
      "href",
      `/servers/${container.id}/backups`,
    )
    expect(
      within(nav).queryByRole("link", { name: "Containers" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Rescue" }),
    ).not.toBeInTheDocument()
    expect(
      within(nav).queryByRole("link", { name: "Operating system" }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole("link", { name: "Back to servers" }),
    ).toHaveAttribute("href", "/servers/containers")
  })

  it("hides pages the caller's access does not grant", async () => {
    const vm = server("vm")
    const owner = {
      id: "6a1c1f1e-0000-4000-8000-000000000002",
      email: "owner@example.com",
      is_admin: false,
      two_factor_active: false,
    }
    panel.on("GET /api/v1/users/me", () => json(owner))
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/access`, () =>
      json({
        full_access: false,
        permissions: ["websocket.connect", "file.read", "activity.read"],
      }),
    )

    renderApp(`/servers/${vm.id}`)

    const nav = await screen.findByRole("navigation", { name: "Server" })
    for (const label of ["Console", "Monitoring", "Activity Log", "Files"]) {
      expect(within(nav).getByRole("link", { name: label })).toBeInTheDocument()
    }
    for (const label of [
      "Network",
      "Firewall",
      "Allocations",
      "Access Control",
      "Schedules",
      "Volumes & Disks",
      "Mounts",
      "Notifications",
      "Transfers",
      "Webhooks",
      "Backups",
      "Server settings",
      "Rescue",
      "Operating system",
    ]) {
      expect(
        within(nav).queryByRole("link", { name: label }),
      ).not.toBeInTheDocument()
    }
  })

  it("renders server pages at their own routes without tabs", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))
    panel.on(`GET /api/v1/servers/${container.id}/firewall`, () =>
      json({ rules: [] }),
    )
    panel.on(`GET /api/v1/servers/${container.id}/allocations`, () =>
      json(page([])),
    )

    renderApp(`/servers/${container.id}/network`)

    expect(
      await screen.findByRole("heading", { name: "Network" }),
    ).toBeInTheDocument()
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
  })

  it("reads the server audit feed on the Activity Log page", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/audit-logs`, () =>
      json({ data: [auditEntry(vm.id)], meta: { next_cursor: null } }),
    )

    renderApp(`/servers/${vm.id}/activity`)

    expect(await screen.findByText("server:power.start")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname === `/api/v1/servers/${vm.id}/audit-logs`,
      ),
    ).toBe(true)
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname === `/api/v1/servers/${vm.id}/activity`,
      ),
    ).toBe(false)
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()
  })

  const serverPermissionCatalog = {
    groups: [
      { area: "websocket", permissions: ["websocket.connect"] },
      {
        area: "control",
        permissions: ["control.start", "control.stop", "control.restart"],
      },
      { area: "file", permissions: ["file.read", "file.update"] },
    ],
  }

  it("lists subusers and adds one with grouped server permissions", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on("GET /api/v1/server-permissions", () =>
      json(serverPermissionCatalog),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/subusers`, () =>
      json(
        page([
          {
            user_id: "6a1c1f1e-0000-4000-8000-0000000000e1",
            email: "bob@example.com",
            permissions: ["websocket.connect", "control.start"],
          },
        ]),
      ),
    )
    panel.on(`POST /api/v1/servers/${vm.id}/subusers`, () =>
      json(
        {
          user_id: "6a1c1f1e-0000-4000-8000-0000000000e2",
          email: "carol@example.com",
          permissions: ["control.start", "file.read"],
        },
        201,
      ),
    )

    renderApp(`/servers/${vm.id}/access-control`)

    expect(
      await screen.findByRole("heading", { name: "Access Control" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("bob@example.com")).toBeInTheDocument()
    expect(screen.getByText("2 permissions")).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Accounts" }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole("table")).toHaveLength(1)
    expect(
      screen.queryByRole("heading", { name: "Organizations" }),
    ).not.toBeInTheDocument()
    expect(screen.getByText("root")).toBeInTheDocument()
    expect(screen.getAllByText("User")).toHaveLength(2)
    const bobRow = screen.getByText("bob@example.com").closest("tr")
    expect(bobRow).not.toBeNull()
    if (bobRow) {
      const type = within(bobRow).getByText("User")
      expect(type.querySelector("svg")).toHaveClass("lucide-user")
    }

    await userEvent.click(screen.getByRole("button", { name: "Add subuser" }))
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(
      within(sheet).getByLabelText("Email"),
      "carol@example.com",
    )
    const fileGroup = within(sheet).getByRole("group", { name: "File" })
    await userEvent.click(
      within(fileGroup).getByRole("checkbox", { name: "Read" }),
    )
    await userEvent.click(within(sheet).getByRole("button", { name: "Add" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname === `/api/v1/servers/${vm.id}/subusers`,
        ),
      ).toBe(true)
    })
    const call = panel.calls.find(
      (call) =>
        call.method === "POST" &&
        new URL(call.url).pathname === `/api/v1/servers/${vm.id}/subusers`,
    )
    if (!call) {
      throw new Error("expected a POST /subusers request")
    }
    const body = await call.json()
    expect(body.email).toBe("carol@example.com")
    expect(body.permissions).toEqual(
      expect.arrayContaining(["file.read", "control.start"]),
    )
  })

  it("edits subuser permissions and removes a subuser after confirmation", async () => {
    const vm = server("vm")
    const subuser = {
      user_id: "6a1c1f1e-0000-4000-8000-0000000000e1",
      email: "bob@example.com",
      permissions: ["websocket.connect", "control.start"],
    }
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on("GET /api/v1/server-permissions", () =>
      json(serverPermissionCatalog),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/subusers`, () =>
      json(page([subuser])),
    )
    panel.on(`PATCH /api/v1/servers/${vm.id}/subusers/${subuser.user_id}`, () =>
      json({
        ...subuser,
        permissions: ["websocket.connect", "file.read"],
      }),
    )
    panel.on(
      `DELETE /api/v1/servers/${vm.id}/subusers/${subuser.user_id}`,
      () => new Response(null, { status: 204 }),
    )

    renderApp(`/servers/${vm.id}/access-control`)

    await userEvent.click(
      await screen.findByRole("button", {
        name: "Actions for bob@example.com",
      }),
    )
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Edit permissions" }),
    )
    const sheet = await screen.findByRole("dialog")
    const fileGroup = within(sheet).getByRole("group", { name: "File" })
    await userEvent.click(
      within(fileGroup).getByRole("checkbox", { name: "Read" }),
    )
    await userEvent.click(within(sheet).getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "PATCH" &&
            new URL(call.url).pathname ===
              `/api/v1/servers/${vm.id}/subusers/${subuser.user_id}`,
        ),
      ).toBe(true)
    })
    const patch = panel.calls.find(
      (call) =>
        call.method === "PATCH" &&
        new URL(call.url).pathname ===
          `/api/v1/servers/${vm.id}/subusers/${subuser.user_id}`,
    )
    if (!patch) {
      throw new Error("expected a PATCH /subusers request")
    }
    const patchBody = await patch.json()
    expect(patchBody.permissions).toEqual(
      expect.arrayContaining(["websocket.connect", "file.read"]),
    )

    await userEvent.click(
      await screen.findByRole("button", {
        name: "Actions for bob@example.com",
      }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Remove" }))
    const alert = await screen.findByRole("alertdialog")
    await userEvent.click(within(alert).getByRole("button", { name: "Remove" }))
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname ===
              `/api/v1/servers/${vm.id}/subusers/${subuser.user_id}`,
        ),
      ).toBe(true)
    })
  })

  it("shows an organization owner with root permission", async () => {
    const organization = {
      id: "6a1c1f1e-0000-4000-8000-0000000000f1",
      name: "Acme",
      slug: "acme",
    }
    const vm = {
      ...server("vm"),
      owner_id: organization.id,
      owner_type: "organization",
      organization_id: organization.id,
    }
    panel.on("GET /api/v1/organizations", () => json(page([organization])))
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on("GET /api/v1/server-permissions", () =>
      json(serverPermissionCatalog),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/subusers`, () => json(page([])))

    renderApp(`/servers/${vm.id}/access-control`)

    expect(await screen.findByText("Acme")).toBeInTheDocument()
    expect(screen.getByText("root")).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Accounts" }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole("table")).toHaveLength(1)
    expect(
      screen.queryByRole("heading", { name: "Organizations" }),
    ).not.toBeInTheDocument()
    const acmeRow = screen.getByText("Acme").closest("tr")
    expect(acmeRow).not.toBeNull()
    if (acmeRow) {
      const type = within(acmeRow).getByText("Org")
      expect(type.querySelector("svg")).toHaveClass("lucide-building-2")
      expect(within(acmeRow).getByText("root")).toBeInTheDocument()
    }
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

  it("returns a virtual machine from container-only routes to Console", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    for (const path of ["startup", "databases", "network"]) {
      renderApp(`/servers/${vm.id}/${path}`)
      expect(
        await screen.findByRole("heading", { name: "Console" }),
      ).toBeInTheDocument()
      expect(
        screen.queryByRole("heading", {
          name:
            path === "network"
              ? "Network"
              : path === "startup"
                ? "Startup"
                : "Databases",
        }),
      ).not.toBeInTheDocument()
      cleanup()
    }
  })
})

describe("the Monitoring page", () => {
  it("stacks the usage charts and switches the selected range", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    renderApp(`/servers/${vm.id}/monitoring`)

    const stats = await waitFor(() => {
      const socket = FakeSocket.find(`/api/v1/servers/${vm.id}/stats/stream`)
      expect(socket).toBeDefined()

      return socket as FakeSocket
    })
    expect(FakeSocket.find("/nodes/")).toBeUndefined()
    let now = 1_000_000
    vi.spyOn(Date, "now").mockImplementation(() => now)
    stats.emit(
      JSON.stringify({
        cpu_centi: 1_250,
        memory_used_mb: 512,
        memory_limit_mb: 1_024,
        memory_limit_display: "1 GiB",
        disk_used_bytes: 5.5 * 1024 ** 3,
        rx_bytes: 1_024,
        tx_bytes: 2_048,
      }),
    )

    expect(
      await screen.findByRole("heading", { name: "Monitoring" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "web-1" }),
    ).not.toBeInTheDocument()
    const main = screen.getByRole("main")
    expect(
      screen.queryByRole("group", { name: "Power actions" }),
    ).not.toBeInTheDocument()
    const sidebar = screen.getByRole("complementary")
    expect(within(sidebar).queryByText(vm.name)).not.toBeInTheDocument()
    for (const title of ["CPU", "RAM", "Disk usage", "Network"]) {
      expect(within(main).getByText(title)).toBeInTheDocument()
    }
    expect(screen.getByTestId("monitoring-cpu-value")).toHaveTextContent("12.5")
    expect(screen.getByTestId("monitoring-memory-value")).toHaveTextContent(
      "50.0",
    )
    expect(screen.getByTestId("monitoring-disk-value")).toHaveTextContent(
      "55.0",
    )
    expect(screen.getByTestId("monitoring-network-value")).toHaveTextContent(
      "0.0 / 0.0",
    )

    now += 1_000
    stats.emit(
      JSON.stringify({
        cpu_centi: 2_500,
        memory_used_mb: 768,
        memory_limit_mb: 1_024,
        memory_limit_display: "1 GiB",
        disk_used_bytes: 6 * 1024 ** 3,
        rx_bytes: 1_024 + 2 * 1024 ** 2,
        tx_bytes: 2_048 + 1024 ** 2,
      }),
    )
    await waitFor(() => {
      expect(screen.getByTestId("monitoring-cpu-value")).toHaveTextContent(
        "25.0",
      )
      expect(screen.getByTestId("monitoring-memory-value")).toHaveTextContent(
        "75.0",
      )
      expect(screen.getByTestId("monitoring-disk-value")).toHaveTextContent(
        "60.0",
      )
      expect(screen.getByTestId("monitoring-network-value")).toHaveTextContent(
        "2.0 / 1.0",
      )
    })

    const range = screen.getByRole("combobox", { name: "Time range" })
    expect(range).toHaveTextContent("Hourly Average")

    await userEvent.click(range)

    for (const label of [
      "Monthly Average",
      "Weekly Average",
      "Hourly Average",
      "Minute Average",
      "Second live view",
    ]) {
      expect(
        await screen.findByRole("option", { name: label }),
      ).toBeInTheDocument()
    }

    await userEvent.click(
      screen.getByRole("option", { name: "Second live view" }),
    )

    expect(range).toHaveTextContent("Second live view")
  })
})

const volume = (serverId: string) => ({
  id: "6a1c1f1e-0000-4000-8000-0000000000c1",
  name: "data-vol",
  pool_id: "pool-1",
  size_gb: 20,
  format: "raw",
  server_id: serverId,
})

const disk = (serverId: string) => ({
  name: "root-disk",
  pool_id: "pool-1",
  size_gb: 10,
  format: "qcow2",
  server_id: serverId,
  node_id: node.id,
})
const mount = (serverId: string) => ({
  id: "6a1c1f1e-0000-4000-8000-0000000000e1",
  name: "Shared data",
  description: null,
  source: "/srv/shared",
  target: "/mnt/shared",
  read_only: false,
  user_mountable: true,
  nodes: [],
  eggs: [],
  servers: [serverId],
})

const backup = (serverId: string) => ({
  id: "6a1c1f1e-0000-4000-8000-0000000000d1",
  server_id: serverId,
  destination_id: "6a1c1f1e-0000-4000-8000-0000000000d2",
  plan_id: null,
  backup_type: "manual",
  status: "succeeded",
  created_at: "2026-12-18T10:00:00Z",
  archive_path: "/backups/one.tar",
  size_bytes: 1024,
  locked: false,
})

const destination = {
  id: "6a1c1f1e-0000-4000-8000-0000000000d2",
  name: "Local",
  kind: "local",
  directory: "/backups",
  bucket: "",
  endpoint: null,
  has_credentials: false,
  nodes: [],
}

describe("the server settings page", () => {
  it("shows the server details, SFTP credentials, notifications, and danger zone cards in order", async () => {
    const vm = server("container")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/addresses`, () =>
      json(
        page([
          {
            address: "203.0.113.10",
            primary: true,
            ipv6: false,
            pool_id: null,
          },
        ]),
      ),
    )

    renderApp(`/servers/${vm.id}/settings`)

    expect(
      await screen.findByRole("heading", { name: "Server details" }),
    ).toBeInTheDocument()
    expect(
      screen
        .getAllByRole("heading", { level: 2 })
        .map((heading) => heading.textContent),
    ).toEqual([
      "Server details",
      "SFTP Credentials",
      "Notifications",
      "Danger zone",
    ])
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Create webhook" }),
    ).not.toBeInTheDocument()
    expect(screen.getByLabelText("Name")).toHaveValue(vm.name)
    expect(screen.getByLabelText("Description")).toHaveValue(vm.notes)
    expect(screen.getByLabelText("Tags")).toHaveValue("")
    await waitFor(() => {
      expect(screen.getByTestId("sftp-ip")).toHaveTextContent("203.0.113.10")
    })
    expect(screen.getByTestId("sftp-ip")).toHaveClass("blur-sm")
    expect(screen.getByTestId("sftp-username")).toHaveTextContent(
      "sftp-username",
    )
    expect(screen.getByTestId("sftp-username")).toHaveClass("blur-sm")
    expect(screen.getByTestId("sftp-password")).toHaveTextContent("••••••••")
    expect(screen.getByTestId("sftp-password")).toHaveClass("blur-sm")
    expect(screen.getByTestId("sftp-url")).toHaveTextContent(
      "sftp://sftp-username@203.0.113.10",
    )
    expect(screen.getByTestId("sftp-url")).toHaveClass("blur-sm")
    const dangerCard = screen
      .getByRole("heading", { name: "Danger zone" })
      .closest<HTMLElement>('[data-slot="card"]')
    expect(dangerCard).not.toBeNull()
    if (dangerCard) {
      expect(
        within(dangerCard).getByRole("button", { name: "Suspend" }),
      ).toBeInTheDocument()
      expect(
        within(dangerCard).getByRole("button", { name: "Delete" }),
      ).toBeInTheDocument()
    }
    expect(screen.getByRole("button", { name: "Generate" })).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Regenerate" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Connect to SFTP" }),
    ).not.toBeInTheDocument()
    const sftpHeader = screen
      .getByRole("heading", { name: "SFTP Credentials" })
      .closest<HTMLElement>('[data-slot="card-header"]')
    expect(sftpHeader).not.toBeNull()
    if (sftpHeader) {
      expect(within(sftpHeader).getByRole("group")).toBeInTheDocument()
      expect(
        within(sftpHeader).getByRole("button", { name: "Generate" }),
      ).toBeInTheDocument()
    }
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument()

    await waitFor(() => {
      for (const title of [
        "Reinstall OS",
        "Clone",
        "Resize",
        "Migration",
        "Lock and suspension",
        "Ownership",
        "Self-shutdown",
        "Volumes",
        "Backups",
        "Files",
        "Web terminal",
        "Installers",
        "Advanced configuration",
        "CD-ROM / ISO",
        "High availability",
        "VNC keymap",
      ]) {
        expect(
          screen.queryByRole("heading", { name: title }),
        ).not.toBeInTheDocument()
      }
    })
    expect(screen.queryByLabelText("Hostname")).not.toBeInTheDocument()
    expect(screen.queryByLabelText("Root password")).not.toBeInTheDocument()
    for (const path of [
      "/api/v1/templates",
      "/api/v1/vps-plans",
      "/api/v1/installers",
      "/api/v1/isos",
      "/api/v1/nodes/placement",
      `/api/v1/servers/${vm.id}/files`,
      `/api/v1/servers/${vm.id}/applications`,
      `/api/v1/servers/${vm.id}/ha`,
      `/api/v1/servers/${vm.id}/vnc/keymap`,
      `/api/v1/servers/${vm.id}/console-sessions`,
      `/api/v1/servers/${vm.id}/volumes`,
      `/api/v1/servers/${vm.id}/disks`,
      `/api/v1/servers/${vm.id}/backups`,
    ]) {
      expect(
        panel.calls.some((call) => new URL(call.url).pathname === path),
      ).toBe(false)
    }
  })

  it("uses the same cards for a container", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))

    renderApp(`/servers/${container.id}/settings`)

    expect(
      await screen.findByRole("heading", { name: "Server details" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Danger zone" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "SFTP Credentials" }),
    ).toBeInTheDocument()
    expect(screen.getByText("To be constructed")).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Notifications" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "Reinstall OS" }),
    ).not.toBeInTheDocument()
    expect(screen.queryByLabelText("Hostname")).not.toBeInTheDocument()
    expect(screen.queryByLabelText("Root password")).not.toBeInTheDocument()
  })

  it("omits SFTP credentials for a virtual machine", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))

    renderApp(`/servers/${vm.id}/settings`)

    expect(
      await screen.findByRole("heading", { name: "Server details" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("heading", { name: "SFTP Credentials" }),
    ).not.toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname ===
          `/api/v1/servers/${vm.id}/sftp/credentials`,
      ),
    ).toBe(false)
  })

  it("shows stored SFTP credentials masked and reveals them", async () => {
    const vm = server("container")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/addresses`, () =>
      json(
        page([
          {
            address: "203.0.113.10",
            primary: true,
            ipv6: false,
            pool_id: null,
          },
        ]),
      ),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/sftp/credentials`, () =>
      json({
        server_id: vm.id,
        username: "leaf-user",
        password: "secret-pw",
        fingerprint: "fp-1",
      }),
    )

    renderApp(`/servers/${vm.id}/settings`)

    expect(
      await screen.findByRole("button", { name: "Show username and password" }),
    ).toBeInTheDocument()
    const sftpHeader = screen
      .getByRole("heading", { name: "SFTP Credentials" })
      .closest<HTMLElement>('[data-slot="card-header"]')
    expect(sftpHeader).not.toBeNull()
    if (sftpHeader) {
      expect(within(sftpHeader).getByRole("group")).toBeInTheDocument()
      expect(
        within(sftpHeader).getByRole("button", { name: "Regenerate" }),
      ).toBeInTheDocument()
      expect(
        within(sftpHeader).getByRole("button", {
          name: "Show username and password",
        }),
      ).toBeInTheDocument()
    }
    await waitFor(() => {
      expect(screen.getByTestId("sftp-ip")).toHaveTextContent("203.0.113.10")
    })
    expect(screen.getByTestId("sftp-ip")).not.toHaveClass("blur-sm")
    expect(screen.getByTestId("sftp-username")).toHaveTextContent("••••••••")
    expect(screen.getByTestId("sftp-password")).toHaveTextContent("••••••••")
    expect(screen.getByTestId("sftp-url")).toHaveTextContent(
      "sftp://••••••••@203.0.113.10",
    )
    expect(screen.queryByText("leaf-user")).not.toBeInTheDocument()
    expect(screen.queryByText("secret-pw")).not.toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Regenerate" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Connect to SFTP" }),
    ).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Show username and password" }),
    )
    expect(screen.getByTestId("sftp-username")).toHaveTextContent("leaf-user")
    expect(screen.getByTestId("sftp-password")).toHaveTextContent("secret-pw")
    expect(screen.getByTestId("sftp-url")).toHaveTextContent(
      "sftp://leaf-user@203.0.113.10",
    )

    await userEvent.click(
      screen.getByRole("button", { name: "Hide username and password" }),
    )
    expect(screen.getByTestId("sftp-username")).toHaveTextContent("••••••••")
    expect(screen.getByTestId("sftp-password")).toHaveTextContent("••••••••")
    expect(screen.getByTestId("sftp-url")).toHaveTextContent(
      "sftp://••••••••@203.0.113.10",
    )
  })

  it("generates and regenerates SFTP credentials", async () => {
    const vm = server("container")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/addresses`, () =>
      json(
        page([
          {
            address: "203.0.113.10",
            primary: true,
            ipv6: false,
            pool_id: null,
          },
        ]),
      ),
    )
    let generated = 0
    panel.on(`POST /api/v1/servers/${vm.id}/sftp/credentials`, () => {
      generated += 1

      return json(
        {
          server_id: vm.id,
          username: "leaf-user",
          password: `generated-${generated}`,
          fingerprint: `fp-${generated}`,
        },
        201,
      )
    })

    renderApp(`/servers/${vm.id}/settings`)

    await userEvent.click(
      await screen.findByRole("button", { name: "Generate" }),
    )
    expect(
      await screen.findByRole("button", {
        name: "Regenerate",
      }),
    ).toBeInTheDocument()
    expect(screen.getByTestId("sftp-username")).toHaveTextContent("••••••••")
    expect(screen.getByTestId("sftp-username")).not.toHaveClass("blur-sm")
    expect(screen.getByTestId("sftp-url")).toHaveTextContent(
      "sftp://••••••••@203.0.113.10",
    )
    expect(screen.queryByText("generated-1")).not.toBeInTheDocument()
    expect(
      await screen.findByRole("button", { name: "Connect to SFTP" }),
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Regenerate" }))
    await waitFor(() => {
      expect(
        panel.calls.filter(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname ===
              `/api/v1/servers/${vm.id}/sftp/credentials`,
        ).length,
      ).toBe(2)
    })
  })

  it("saves the name, description, and tags", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`PATCH /api/v1/servers/${vm.id}`, () =>
      json({ ...vm, name: "web-2" }),
    )
    panel.on(`PUT /api/v1/servers/${vm.id}/notes`, () =>
      json({ ...vm, notes: "Primary web", tags: ["prod", "web"] }),
    )

    renderApp(`/servers/${vm.id}/settings`)

    await screen.findByRole("heading", { name: "Server details" })
    const name = screen.getByLabelText("Name")
    await userEvent.clear(name)
    await userEvent.type(name, "web-2")
    await userEvent.type(screen.getByLabelText("Description"), "Primary web")
    await userEvent.type(screen.getByLabelText("Tags"), "prod, web{Enter}")
    expect(screen.getByText("prod")).toBeInTheDocument()
    expect(screen.getByText("web")).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "PATCH" &&
            new URL(call.url).pathname === `/api/v1/servers/${vm.id}`,
        ),
      ).toBe(true)
    })
    const patch = panel.calls.find(
      (call) =>
        call.method === "PATCH" &&
        new URL(call.url).pathname === `/api/v1/servers/${vm.id}`,
    )
    expect(await patch?.json()).toEqual({ name: "web-2" })

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "PUT" &&
            new URL(call.url).pathname === `/api/v1/servers/${vm.id}/notes`,
        ),
      ).toBe(true)
    })
    const notes = panel.calls.find(
      (call) =>
        call.method === "PUT" &&
        new URL(call.url).pathname === `/api/v1/servers/${vm.id}/notes`,
    )
    expect(await notes?.json()).toEqual({
      notes: "Primary web",
      tags: ["prod", "web"],
    })
  })

  it("suspends and unsuspends the server", async () => {
    const vm = server("vm")
    let suspended = false
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json({ ...vm, suspended }))
    panel.on(`POST /api/v1/servers/${vm.id}/suspend`, () => {
      suspended = true

      return json({ ...vm, suspended })
    })
    panel.on(`POST /api/v1/servers/${vm.id}/unsuspend`, () => {
      suspended = false

      return json({ ...vm, suspended })
    })

    renderApp(`/servers/${vm.id}/settings`)

    await userEvent.click(
      await screen.findByRole("button", { name: "Suspend" }),
    )
    expect(
      await screen.findByRole("button", { name: "Unsuspend" }),
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Unsuspend" }))
    expect(
      await screen.findByRole("button", { name: "Suspend" }),
    ).toBeInTheDocument()
  })

  it("deletes the server after confirmation", async () => {
    const container = server("container")
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))
    panel.on(`DELETE /api/v1/servers/${container.id}`, () =>
      json({ ...container, status: "deleting" }, 202),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/nodes/placement", () => json(page([])))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/vps-plans", () => json(page([])))

    renderApp(`/servers/${container.id}/settings`)

    await userEvent.click(await screen.findByRole("button", { name: "Delete" }))
    const alert = await screen.findByRole("alertdialog")
    await userEvent.click(within(alert).getByRole("button", { name: "Delete" }))
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname === `/api/v1/servers/${container.id}`,
        ),
      ).toBe(true)
    })
    expect(
      await screen.findByRole("heading", { name: "Containers" }),
    ).toBeInTheDocument()
  })
})

describe("the server Volumes & Disks page", () => {
  it("lists volumes, disks, and mounts together and detaches a volume", async () => {
    const vm = server("vm")
    const attachedVolume = volume(vm.id)
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/volumes`, () =>
      json(page([attachedVolume])),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/disks`, () =>
      json(page([disk(vm.id)])),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/mounts`, () =>
      json(page([mount(vm.id)])),
    )
    panel.on(`POST /api/v1/volumes/${attachedVolume.id}/detach`, () =>
      json({ ...attachedVolume, server_id: null }),
    )

    renderApp(`/servers/${vm.id}/storage`)

    expect(
      await screen.findByRole("heading", { name: "Volumes & Disks" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("data-vol")).toBeInTheDocument()
    const table = screen.getByRole("table")
    expect(within(table).getByText("root-disk")).toBeInTheDocument()
    expect(within(table).getByText("Shared data")).toBeInTheDocument()
    expect(within(table).getByText("Volume")).toBeInTheDocument()
    expect(within(table).getByText("Disk")).toBeInTheDocument()
    expect(within(table).getByText("Mount")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for data-vol" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Detach" }))
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname ===
              `/api/v1/volumes/${attachedVolume.id}/detach`,
        ),
      ).toBe(true)
    })
  })

  it("skips the disks request when the caller cannot view disks", async () => {
    const owner = {
      id: "6a1c1f1e-0000-4000-8000-000000000001",
      email: "owner@example.com",
      is_admin: false,
      two_factor_active: false,
    }
    const container = { ...server("container"), owner_id: owner.id }
    panel.on("GET /api/v1/users/me", () => json(owner))
    panel.on(`GET /api/v1/servers/${container.id}`, () => json(container))
    panel.on(`GET /api/v1/servers/${container.id}/volumes`, () =>
      json(page([volume(container.id)])),
    )

    renderApp(`/servers/${container.id}/storage`)

    expect(await screen.findByText("data-vol")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname ===
          `/api/v1/servers/${container.id}/disks`,
      ),
    ).toBe(false)
  })
  it("lets a mount-only subuser manage mounts without volume or disk requests", async () => {
    const owner = {
      id: "6a1c1f1e-0000-4000-8000-000000000002",
      email: "owner@example.com",
      is_admin: false,
      two_factor_active: false,
    }
    const vm = server("vm")
    const attachedMount = mount(vm.id)
    panel.on("GET /api/v1/users/me", () => json(owner))
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/access`, () =>
      json({
        full_access: false,
        permissions: ["mount.read", "mount.update"],
      }),
    )
    panel.on(`GET /api/v1/servers/${vm.id}/mounts`, () =>
      json(page([attachedMount])),
    )
    panel.on(
      `POST /api/v1/servers/${vm.id}/mounts`,
      () => new Response(null, { status: 204 }),
    )
    panel.on(
      `DELETE /api/v1/servers/${vm.id}/mounts/${attachedMount.id}`,
      () => new Response(null, { status: 204 }),
    )

    renderApp(`/servers/${vm.id}/storage`)

    expect(await screen.findByText("Shared data")).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname === `/api/v1/servers/${vm.id}/volumes`,
      ),
    ).toBe(false)
    expect(
      panel.calls.some(
        (call) =>
          new URL(call.url).pathname === `/api/v1/servers/${vm.id}/disks`,
      ),
    ).toBe(false)

    await userEvent.click(screen.getByRole("button", { name: "Attach mount" }))
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Mount id"), "mount-2")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Attach mount" }),
    )
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname === `/api/v1/servers/${vm.id}/mounts`,
        ),
      ).toBe(true)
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
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname ===
              `/api/v1/servers/${vm.id}/mounts/${attachedMount.id}`,
        ),
      ).toBe(true)
    })
  })
})

describe("the server Backups page", () => {
  it("lists backups and restores one", async () => {
    const vm = server("vm")
    const record = backup(vm.id)
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/backups`, () => json(page([record])))
    panel.on(`POST /api/v1/backups/${record.id}/restore`, () =>
      json({ ...record, status: "restoring" }),
    )

    renderApp(`/servers/${vm.id}/backups`)

    expect(
      await screen.findByRole("heading", { name: "Backups" }),
    ).toBeInTheDocument()
    expect(await screen.findByText("manual")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: `Actions for ${record.id}` }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Restore" }))
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname ===
              `/api/v1/backups/${record.id}/restore`,
        ),
      ).toBe(true)
    })
  })

  it("creates a backup from the sheet", async () => {
    const vm = server("vm")
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/backups`, () => json(page([])))
    panel.on("GET /api/v1/backups/servers", () => json(page([destination])))
    panel.on("POST /api/v1/backups", () => json(backup(vm.id), 201))

    renderApp(`/servers/${vm.id}/backups`)

    await userEvent.click(
      await screen.findByRole("button", { name: "Create backup" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.click(
      within(sheet).getByRole("combobox", { name: "Destination" }),
    )
    await userEvent.click(await screen.findByRole("option", { name: "Local" }))
    await userEvent.click(within(sheet).getByRole("button", { name: "Create" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname === "/api/v1/backups",
        ),
      ).toBe(true)
    })
    const call = panel.calls.find(
      (call) =>
        call.method === "POST" &&
        new URL(call.url).pathname === "/api/v1/backups",
    )
    expect(await call?.json()).toEqual({
      server_id: vm.id,
      destination_id: destination.id,
      backup_type: "manual",
    })
  })
})
