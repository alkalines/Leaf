import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, problem } from "@/test/panel"
import { renderApp } from "@/test/render"
import { FakeSocket } from "@/test/socket"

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

const vmTemplate = {
  id: "t-vm",
  name: "ubuntu.qcow2",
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

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/servers/${server("stopped").id}/power-actions`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server("stopped").id}/access`, () =>
    json({ full_access: true, permissions: [] }),
  )
  panel.on(`GET /api/v1/servers/${server("stopped").id}/allocations`, () =>
    json(page([])),
  )
})

describe("the server list", () => {
  it("creates a server and follows it from provisioning to running", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/templates", () => json(page([vmTemplate])))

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
    await userEvent.click(screen.getByLabelText("Operating system"))
    await userEvent.click(
      await screen.findByRole("option", { name: "ubuntu.qcow2" }),
    )
    expect(screen.queryByLabelText("VPC")).not.toBeInTheDocument()
    expect(
      panel.calls.some((call) => new URL(call.url).pathname === "/api/v1/vpcs"),
    ).toBe(false)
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
    panel.on("GET /api/v1/templates", () => json(page([vmTemplate])))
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
    await userEvent.click(screen.getByLabelText("Operating system"))
    await userEvent.click(
      await screen.findByRole("option", { name: "ubuntu.qcow2" }),
    )
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the node is offline",
    )
  })

  it("shows why a failed server failed", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/templates", () => json(page([vmTemplate])))
    panel.on("GET /api/v1/servers", () =>
      json(
        page([
          {
            ...server("error"),
            error_reason:
              "node agent could not create the instance: unsupported image format",
          },
        ]),
      ),
    )

    renderApp("/servers")

    expect(
      await screen.findByText(
        "node agent could not create the instance: unsupported image format",
      ),
    ).toBeInTheDocument()
  })

  it("creates a container from an egg", async () => {
    const egg = {
      id: "6a1c1f1e-0000-4000-8000-0000000000e1",
      name: "Paper",
      identifier: "paper",
      author: "support",
      description: "Minecraft server",
      docker_images: [
        "ghcr.io/pelican-eggs/yolks:java_25",
        "ghcr.io/pelican-eggs/yolks:java_21",
      ],
      startup_commands: ["java -jar server.jar", "java -Xmx2G -jar server.jar"],
      features: [],
      file_denylist: [],
      force_outgoing_ip: false,
      tags: [],
      version: "1.0.0",
    }
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/eggs", () => json(page([egg])))
    panel.on("GET /api/v1/eggs/" + egg.id + "/variables", () =>
      json(
        page([
          {
            id: "variable-user-agent",
            egg_id: egg.id,
            name: "User Agent",
            description: "Required to use the paper fill API.",
            env_variable: "USER_AGENT",
            default_value: "",
            rules: ["required"],
            required: true,
            sort_order: 1,
            user_viewable: false,
            user_editable: false,
          },
        ]),
      ),
    )
    panel.on("GET /api/v1/allocations/available", () => json(page([])))
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/servers", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json({ ...server("provisioning"), kind: "game" }, 202)
    })

    renderApp("/servers/containers")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )

    for (const label of [
      "Name",
      "External ID",
      "Node",
      "Owner",
      "Allocation",
      "Egg",
      "Startup command",
      "Docker image",
      "Cores",
      "Memory MB",
      "Disk GB",
      "Swap",
      "CPU threads",
      "OOM killer",
      "Allocation limit",
      "Database limit",
      "Backup limit",
    ]) {
      expect(screen.getByLabelText(label)).toBeInTheDocument()
    }
    for (const label of [
      "Operating system",
      "ISO",
      "Hostname",
      "Plan",
      "IPv6",
    ]) {
      expect(screen.queryByLabelText(label)).not.toBeInTheDocument()
    }

    await userEvent.type(screen.getByLabelText("Name"), "minecraft-01")
    await userEvent.click(screen.getByLabelText("Egg"))
    await userEvent.click(await screen.findByRole("option", { name: "Paper" }))
    await userEvent.click(screen.getByLabelText("Startup command"))
    await userEvent.click(
      await screen.findByRole("option", {
        name: "java -Xmx2G -jar server.jar",
      }),
    )
    await userEvent.click(screen.getByLabelText("Docker image"))
    await userEvent.click(
      await screen.findByRole("option", {
        name: "ghcr.io/pelican-eggs/yolks:java_21",
      }),
    )
    await userEvent.type(await screen.findByLabelText("User Agent"), "leaf/1.0")
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    await waitFor(() => {
      expect(body.kind).toBe("game")
    })
    expect(body.egg_id).toBe(egg.id)
    expect(body.startup).toBe("java -Xmx2G -jar server.jar")
    expect(body.image).toBe("ghcr.io/pelican-eggs/yolks:java_21")
    expect(body.egg_variables).toEqual({ USER_AGENT: "leaf/1.0" })
    expect(body.template_id).toBeUndefined()
    expect(body.iso_id).toBeUndefined()
  })

  it("lets the container dialog pick the node allocation", async () => {
    const egg = {
      id: "6a1c1f1e-0000-4000-8000-0000000000e3",
      name: "Paper",
      identifier: "paper",
      author: "support",
      description: "Minecraft server",
      docker_images: ["ghcr.io/pelican-eggs/yolks:java_21"],
      startup_commands: ["java -jar server.jar"],
      features: [],
      file_denylist: [],
      force_outgoing_ip: false,
      tags: [],
      version: "1.0.0",
    }
    const allocations = [
      {
        id: "allocation-1",
        address: "host.docker.internal:25565",
        port: 25565,
        alias: null,
        show_port: true,
      },
      {
        id: "allocation-2",
        address: "10.0.0.5:25566",
        port: 25566,
        alias: "play.example.com",
        show_port: true,
      },
    ]
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/eggs", () => json(page([egg])))
    panel.on("GET /api/v1/allocations/available", () => json(page(allocations)))
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/servers", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json({ ...server("provisioning"), kind: "game" }, 202)
    })

    renderApp("/servers/containers")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )
    await userEvent.type(screen.getByLabelText("Name"), "minecraft-02")
    await userEvent.click(screen.getByLabelText("Egg"))
    await userEvent.click(await screen.findByRole("option", { name: "Paper" }))
    await userEvent.click(screen.getByLabelText("Allocation"))
    expect(
      await screen.findByRole("option", {
        name: "host.docker.internal:25565",
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("option", { name: "play.example.com:25566" }),
    ).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("option", { name: "play.example.com:25566" }),
    )
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    await waitFor(() => {
      expect(body.kind).toBe("game")
    })
    expect(body.allocation_id).toBe("allocation-2")
    const listed = panel.calls.find(
      (call) => new URL(call.url).pathname === "/api/v1/allocations/available",
    )
    expect(listed).toBeDefined()
    expect(new URL(listed!.url).searchParams.get("node_id")).toBe(node.id)
  })

  it("waits for a node before offering its allocations", async () => {
    const secondNode = {
      ...node,
      id: "6a1c1f1e-0000-4000-8000-00000000000c",
      name: "wsl",
      hostname: "host.docker.internal",
    }
    const allocation = {
      id: "allocation-1",
      address: "host.docker.internal:25566",
      port: 25566,
      alias: "localhost",
      show_port: true,
    }
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(
        page([
          { id: node.id, name: node.name, status: node.status },
          {
            id: secondNode.id,
            name: secondNode.name,
            status: secondNode.status,
          },
        ]),
      ),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/eggs", () => json(page([])))
    panel.on("GET /api/v1/allocations/available", () =>
      json(page([allocation])),
    )

    renderApp("/servers/containers")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )

    const allocationControl = screen.getByLabelText("Allocation")
    expect(allocationControl).toBeDisabled()
    expect(screen.getByText("Pick a node first")).toBeInTheDocument()

    await userEvent.click(screen.getByLabelText("Node"))
    await userEvent.click(await screen.findByRole("option", { name: "wsl" }))
    expect(screen.getByLabelText("Allocation")).toBeEnabled()

    await userEvent.click(screen.getByLabelText("Allocation"))
    expect(
      await screen.findByRole("option", { name: "localhost:25566" }),
    ).toBeInTheDocument()
    const listed = panel.calls.find(
      (call) => new URL(call.url).pathname === "/api/v1/allocations/available",
    )
    expect(listed).toBeDefined()
    expect(new URL(listed!.url).searchParams.get("node_id")).toBe(secondNode.id)
  })

  it("keeps the ISO field in the virtual machine creation dialog", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/templates", () => json(page([])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/vps-plans", () => json(page([])))

    renderApp("/servers/vms")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )

    for (const label of [
      "Operating system",
      "ISO",
      "Hostname",
      "Plan",
      "IPv6",
    ]) {
      expect(screen.getByLabelText(label)).toBeInTheDocument()
    }
    expect(screen.queryByLabelText("Allocation")).not.toBeInTheDocument()
    expect(screen.queryByLabelText("OOM killer")).not.toBeInTheDocument()
  })

  it("lists only VM templates in the virtual machine dialog", async () => {
    const templates = [
      {
        id: "t-vm",
        name: "ubuntu.qcow2",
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
        download_mode: "all_nodes",
      },
      {
        id: "t-ct",
        name: "alpine-rootfs.tar",
        kind: "container",
        enabled: true,
        available: true,
        description: "",
        distribution: "Alpine",
        version: "3.22",
        architecture: "x86_64",
        format: "tar",
        status: "ready",
        media_group: null,
        download_mode: "dynamic",
      },
    ]
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/templates", () => json(page(templates)))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/vps-plans", () => json(page([])))

    renderApp("/servers/vms")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )
    await userEvent.click(screen.getByLabelText("Operating system"))

    expect(
      await screen.findByRole("option", { name: "ubuntu.qcow2" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("option", { name: "alpine-rootfs.tar" }),
    ).not.toBeInTheDocument()
  })

  it("requires an operating system and sends template_id without a fixed image", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/templates", () => json(page([vmTemplate])))
    panel.on("GET /api/v1/isos", () => json(page([])))
    panel.on("GET /api/v1/vps-plans", () => json(page([])))
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/servers", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json(server("provisioning"), 202)
    })

    renderApp("/servers/vms")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )
    expect(screen.getByRole("button", { name: "Create" })).toBeDisabled()

    await userEvent.click(screen.getByLabelText("Operating system"))
    await userEvent.click(
      await screen.findByRole("option", { name: "ubuntu.qcow2" }),
    )
    await userEvent.type(screen.getByLabelText("Name"), "vm-01")
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    await waitFor(() => {
      expect(body.template_id).toBe(vmTemplate.id)
    })
    expect(body).not.toHaveProperty("image")
  })

  it("sends the container limits and egg without VM-only fields", async () => {
    const egg = {
      id: "6a1c1f1e-0000-4000-8000-0000000000e2",
      name: "Vanilla",
      identifier: "vanilla",
      author: "support",
      description: "Vanilla server",
      docker_images: ["ghcr.io/pelican-eggs/yolks:java_21"],
      startup_commands: ["java -jar server.jar"],
      features: [],
      file_denylist: [],
      force_outgoing_ip: false,
      tags: [],
      version: "1.0.0",
    }
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes/placement", () =>
      json(page([{ id: node.id, name: node.name, status: node.status }])),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))
    panel.on("GET /api/v1/eggs", () => json(page([egg])))
    panel.on("GET /api/v1/allocations/available", () => json(page([])))
    let body: Record<string, unknown> = {}
    panel.on("POST /api/v1/servers", async (request) => {
      body = (await request.json()) as Record<string, unknown>

      return json({ ...server("provisioning"), kind: "game" }, 202)
    })

    renderApp("/servers/containers")

    await userEvent.click(
      await screen.findByRole(
        "button",
        { name: "New server" },
        { timeout: 30_000 },
      ),
    )
    await userEvent.type(screen.getByLabelText("Name"), "container-01")
    await userEvent.type(screen.getByLabelText("External ID"), "ext-1")
    await userEvent.click(screen.getByLabelText("Egg"))
    await userEvent.click(
      await screen.findByRole("option", { name: "Vanilla" }),
    )
    await userEvent.type(screen.getByLabelText("CPU threads"), "0-1")
    await userEvent.click(screen.getByRole("button", { name: "Create" }))

    await waitFor(() => {
      expect(body.kind).toBe("game")
    })
    expect(body).toMatchObject({
      name: "container-01",
      external_id: "ext-1",
      egg_id: egg.id,
      startup: "java -jar server.jar",
      cpu_threads: "0-1",
      swap_mb: 0,
      oom_killer: false,
      allocation_limit: 0,
      database_limit: 0,
      backup_limit: 0,
    })
    for (const field of [
      "iso_id",
      "plan_id",
      "hostname",
      "ipv6",
      "template_id",
      "allocation_id",
    ]) {
      expect(body).not.toHaveProperty(field)
    }
  })
})

describe("the server detail", () => {
  it("shows the server header with Start for a stopped server on the Console page", async () => {
    const stopped = server("stopped")
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${stopped.id}`, () => json(stopped))

    renderApp(`/servers/${stopped.id}`)

    expect(
      await screen.findByRole("heading", { name: "Console" }),
    ).toBeInTheDocument()
    expect(screen.queryByText("Live usage")).not.toBeInTheDocument()
    expect(screen.queryByText("Specification")).not.toBeInTheDocument()

    const main = screen.getByRole("main")
    expect(main.firstElementChild).toHaveClass("max-w-none")
    const name = within(main).getByText("Name").parentElement
    expect(name).toHaveTextContent("e2e-server")
    expect(within(main).getAllByText("e2e-server")).toHaveLength(1)
    expect(within(main).getAllByText("stopped")).toHaveLength(1)
    for (const label of ["CPU", "Memory", "Disk"]) {
      expect(within(main).queryByText(label)).not.toBeInTheDocument()
    }
    const start = within(main).getByRole("button", { name: "Start" })
    expect(start.querySelector("svg")).toHaveClass("lucide-play")
    expect(start).toHaveAttribute("data-variant", "outline")
    for (const action of ["Stop", "Restart", "Kill"]) {
      expect(
        within(main).queryByRole("button", { name: action }),
      ).not.toBeInTheDocument()
    }

    expect(screen.getAllByRole("button", { name: "Start" })).toHaveLength(1)
    const sidebar = screen.getByRole("complementary")
    expect(within(sidebar).queryByText("e2e-server")).not.toBeInTheDocument()
    expect(
      within(sidebar).queryByLabelText("Server usage"),
    ).not.toBeInTheDocument()
  })

  it("shows the server details, usage, and primary address on the Console page", async () => {
    const running = server("running")
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${running.id}`, () => json(running))
    panel.on(`GET /api/v1/servers/${running.id}/allocations`, () =>
      json(
        page([
          {
            id: "allocation-1",
            node_id: node.id,
            server_id: running.id,
            ip: "203.0.113.10",
            address: "203.0.113.10:25565",
            port: 25565,
            alias: null,
            locked: false,
            notes: "",
            show_port: true,
            primary: false,
          },
          {
            id: "allocation-2",
            node_id: node.id,
            server_id: running.id,
            ip: "203.0.113.11",
            address: "203.0.113.11:25566",
            port: 25566,
            alias: null,
            locked: false,
            notes: "",
            show_port: true,
            primary: true,
          },
        ]),
      ),
    )

    renderApp(`/servers/${running.id}`)

    expect(
      await screen.findByRole("heading", { name: "Console" }),
    ).toBeInTheDocument()
    const main = screen.getByRole("main")
    const detail = (label: string) =>
      within(main).getByText(label).parentElement
    expect(detail("Name")).toHaveTextContent("e2e-server")
    expect(detail("Status")).toHaveTextContent("running")
    expect(
      await within(main).findByText("203.0.113.11:25566"),
    ).toBeInTheDocument()
    expect(detail("Address")).toHaveTextContent("203.0.113.11:25566")

    const stats = await waitFor(() => {
      const socket = FakeSocket.find(
        `/api/v1/servers/${running.id}/stats/stream`,
      )
      expect(socket).toBeDefined()

      return socket as FakeSocket
    })
    expect(FakeSocket.find("/nodes/")).toBeUndefined()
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

    await waitFor(() => {
      expect(detail("CPU")).toHaveTextContent("12.5%")
      expect(detail("Memory")).toHaveTextContent("50.0%")
      expect(detail("Disk")).toHaveTextContent("5.50 GiB / 10 GiB")
    })
  })

  it("shows the primary allocation alias on the Console page", async () => {
    const running = server("running")
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${running.id}`, () => json(running))
    panel.on(`GET /api/v1/servers/${running.id}/allocations`, () =>
      json(
        page([
          {
            id: "allocation-1",
            node_id: node.id,
            server_id: running.id,
            ip: "203.0.113.11",
            address: "203.0.113.11:25566",
            port: 25566,
            alias: "play.example.com",
            locked: false,
            notes: "",
            show_port: true,
            primary: true,
          },
        ]),
      ),
    )

    renderApp(`/servers/${running.id}`)

    const main = await screen.findByRole("main")
    const detail = (label: string) =>
      within(main).getByText(label).parentElement
    expect(
      await within(main).findByText("play.example.com:25566"),
    ).toBeInTheDocument()
    expect(detail("Address")).toHaveTextContent("play.example.com:25566")
  })

  it("shows a VM's guest IP without an allocation port on the Console page", async () => {
    const vm = { ...server("running"), kind: "vm" }
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${vm.id}`, () => json(vm))
    panel.on(`GET /api/v1/servers/${vm.id}/allocations`, () =>
      json(
        page([
          {
            id: "allocation-1",
            node_id: node.id,
            server_id: vm.id,
            ip: "203.0.113.10",
            address: "203.0.113.10:25565",
            port: 25565,
            alias: null,
            locked: false,
            notes: "",
            show_port: true,
            primary: true,
          },
        ]),
      ),
    )
    panel.on(`POST /api/v1/servers/${vm.id}/vnc/sessions`, () =>
      json({
        host: "node-1",
        port: 10380,
        password: "session-pw",
        keymap: "en-us",
        websocket_path: "/",
      }),
    )

    renderApp(`/servers/${vm.id}`)

    expect(
      await screen.findByRole("heading", { name: "Console" }),
    ).toBeInTheDocument()
    const main = screen.getByRole("main")
    const stats = await waitFor(() => {
      const socket = FakeSocket.find(`/api/v1/servers/${vm.id}/stats/stream`)
      expect(socket).toBeDefined()

      return socket as FakeSocket
    })
    stats.emit(
      JSON.stringify({
        cpu_centi: 0,
        memory_used_mb: 0,
        memory_limit_mb: 1024,
        memory_limit_display: "1 GiB",
        disk_used_bytes: 0,
        rx_bytes: 0,
        tx_bytes: 0,
        guest_ip: "10.210.0.149",
      }),
    )
    expect(await within(main).findByText("10.210.0.149")).toBeInTheDocument()
    expect(within(main).getByText("Address").parentElement).toHaveTextContent(
      "10.210.0.149",
    )
    expect(screen.queryByText("203.0.113.10:25565")).not.toBeInTheDocument()
  })

  it("shows Stop and Restart for a running server and switches to Kill while stopping", async () => {
    const running = server("running")
    let history: unknown[] = []
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${running.id}`, () => json(running))
    panel.on(`GET /api/v1/servers/${running.id}/power-actions`, () =>
      json(page(history)),
    )
    panel.on(`POST /api/v1/servers/${running.id}/power-actions`, () => {
      const record = {
        action: "stop",
        status: "requested",
        requested_by: admin.id,
        error: null,
      }
      history = [record]

      return json(record, 202)
    })

    renderApp(`/servers/${running.id}`)

    const main = await screen.findByRole("main")
    const stop = await within(main).findByRole("button", { name: "Stop" })
    expect(stop.querySelector("svg")).toHaveClass("lucide-pause")
    expect(stop).toHaveAttribute("data-variant", "outline")
    const restart = within(main).getByRole("button", { name: "Restart" })
    expect(restart.querySelector("svg")).toHaveClass("lucide-rotate-cw")
    expect(restart).toHaveAttribute("data-variant", "outline")
    const group = stop.parentElement
    expect(group).not.toBeNull()
    if (group) {
      expect(group).toHaveStyle({
        gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
      })
    }
    expect(
      within(main).queryByRole("button", { name: "Start" }),
    ).not.toBeInTheDocument()
    expect(
      within(main).queryByRole("button", { name: "Kill" }),
    ).not.toBeInTheDocument()

    await userEvent.click(stop)

    const kill = await within(main).findByRole("button", { name: "Kill" })
    expect(kill).toHaveAttribute("data-variant", "destructive")
    expect(kill.querySelector("svg")).toHaveClass("lucide-octagon-x")
    expect(
      within(main).queryByRole("button", { name: "Stop" }),
    ).not.toBeInTheDocument()
    expect(
      within(main).queryByRole("button", { name: "Restart" }),
    ).not.toBeInTheDocument()

    const call = panel.calls.find(
      (request) =>
        request.method === "POST" &&
        new URL(request.url).pathname ===
          `/api/v1/servers/${running.id}/power-actions`,
    )
    expect(await call?.json()).toEqual({ action: "stop" })
  })

  it("shows a destructive Kill button while a stop request is pending", async () => {
    const running = server("running")
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${running.id}`, () => json(running))
    panel.on(`GET /api/v1/servers/${running.id}/power-actions`, () =>
      json(
        page([
          {
            action: "stop",
            status: "requested",
            requested_by: admin.id,
            error: null,
          },
        ]),
      ),
    )
    panel.on(`POST /api/v1/servers/${running.id}/power-actions`, () =>
      json(
        {
          action: "kill",
          status: "requested",
          requested_by: admin.id,
          error: null,
        },
        202,
      ),
    )

    renderApp(`/servers/${running.id}`)

    const main = await screen.findByRole("main")
    const kill = await within(main).findByRole("button", { name: "Kill" })
    expect(kill).toHaveAttribute("data-variant", "destructive")
    expect(
      within(main).queryByRole("button", { name: "Stop" }),
    ).not.toBeInTheDocument()
    expect(
      within(main).queryByRole("button", { name: "Restart" }),
    ).not.toBeInTheDocument()

    await userEvent.click(kill)
    await waitFor(() => {
      expect(
        panel.calls.some(
          (request) =>
            request.method === "POST" &&
            new URL(request.url).pathname ===
              `/api/v1/servers/${running.id}/power-actions`,
        ),
      ).toBe(true)
    })
    const call = panel.calls.find(
      (request) =>
        request.method === "POST" &&
        new URL(request.url).pathname ===
          `/api/v1/servers/${running.id}/power-actions`,
    )
    expect(await call?.json()).toEqual({ action: "kill" })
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

    expect(
      await screen.findByText(/Start the server to attach a console/),
    ).toBeInTheDocument()
  })
})
