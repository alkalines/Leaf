import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { RuleView, ServerFirewallView } from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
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

const server = {
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  name: "web-1",
  kind: "container",
  cores: 2,
  memory_mb: 1024,
  disk_gb: 10,
  image: "images:alpine/3.22",
  node_id: node.id,
  owner_id: admin.id,
  owner_type: "user",
  organization_id: null,
  status: "running",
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
}

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

const rule = (overrides: Partial<RuleView> = {}): RuleView => ({
  action: "allow",
  source: "0.0.0.0/0",
  destination: "0.0.0.0/0",
  ports: "22",
  protocol: "tcp",
  ...overrides,
})

function mockFirewall(initial: RuleView[]) {
  let rules = initial
  const state = (): ServerFirewallView => ({
    server_id: server.id,
    node_id: node.id,
    plan_id: null,
    rules,
    forwarded_ports: [],
    mappings: [],
  })
  panel.on(`GET /api/v1/servers/${server.id}/firewall`, () => json(state()))
  panel.on(
    `PUT /api/v1/servers/${server.id}/firewall/rules`,
    async (request) => {
      const body = (await request.json()) as { rules: RuleView[] }
      rules = body.rules

      return json(state())
    },
  )
  panel.on(`DELETE /api/v1/servers/${server.id}/firewall`, () => {
    rules = []

    return new Response(null, { status: 204 })
  })

  return () => rules
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/users/me", () => json(admin))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/servers/${server.id}`, () => json(server))
  panel.on(`GET /api/v1/servers/${server.id}/power-actions`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server.id}/access`, () =>
    json({ full_access: true, permissions: [] }),
  )
  panel.on(`GET /api/v1/servers/${server.id}/allocations`, () => json(page([])))
})

describe("the server firewall page", () => {
  it("starts in simple mode and adds a port from a sheet preset", async () => {
    const readRules = mockFirewall([])
    renderApp(`/servers/${server.id}/network`)

    expect(
      await screen.findByRole("heading", { name: "Network" }),
    ).toBeInTheDocument()
    const firewallHeading = await screen.findByRole("heading", {
      name: "Firewall",
      level: 2,
    })
    expect(firewallHeading).toBeInTheDocument()
    expect(firewallHeading.closest('[data-slot="card"]')).not.toBeNull()
    expect(
      await screen.findByRole("heading", { name: "Allocations", level: 2 }),
    ).toBeInTheDocument()
    const modeGroup = screen.getByRole("group", { name: "Firewall mode" })
    const simple = within(modeGroup).getByRole("button", { name: "Simple" })
    expect(simple).toHaveAttribute("aria-pressed", "true")
    expect(simple.querySelector("svg")).not.toBeNull()
    const advanced = within(modeGroup).getByRole("button", {
      name: "Advanced",
    })
    expect(advanced).toHaveAttribute("aria-pressed", "false")
    expect(advanced.querySelector("svg")).not.toBeNull()
    expect(
      screen.getByRole("button", { name: "Disable firewall" }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("combobox", { name: "Action" }),
    ).not.toBeInTheDocument()

    await userEvent.click(
      await screen.findByRole("button", { name: "Add rule" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.click(
      within(sheet).getByRole("button", { name: /^Standard HTTP · 80$/ }),
    )
    expect(within(sheet).getByLabelText("Port")).toHaveValue("80")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Add rule" }),
    )

    await waitFor(() => {
      expect(readRules()).toEqual([
        {
          action: "allow",
          source: "0.0.0.0/0",
          destination: "0.0.0.0/0",
          ports: "80",
          protocol: "tcp",
        },
      ])
    })
    expect(await screen.findByText("80")).toBeInTheDocument()
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
  })

  it("keeps the simple mode sheet open with the API refusal", async () => {
    mockFirewall([])
    panel.on(`PUT /api/v1/servers/${server.id}/firewall/rules`, () =>
      problem(422, "not a port"),
    )
    renderApp(`/servers/${server.id}/network`)

    await userEvent.click(
      await screen.findByRole("button", { name: "Add rule" }),
    )
    const sheet = await screen.findByRole("dialog")
    await userEvent.type(within(sheet).getByLabelText("Port"), "99999")
    await userEvent.click(
      within(sheet).getByRole("button", { name: "Add rule" }),
    )

    expect(await within(sheet).findByRole("alert")).toHaveTextContent(
      "not a port",
    )
    expect(screen.getByRole("dialog")).toBeInTheDocument()
  })

  it("removes a port from the simple mode table", async () => {
    const readRules = mockFirewall([
      rule({ ports: "80" }),
      rule({ ports: "443" }),
    ])
    renderApp(`/servers/${server.id}/network`)

    await screen.findByText("443")
    await userEvent.click(
      await screen.findByRole("button", { name: "Actions for 80" }),
    )
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Remove" }),
    )

    await waitFor(() => {
      expect(readRules()).toEqual([rule({ ports: "443" })])
    })
    expect(screen.queryByText("80")).not.toBeInTheDocument()
  })

  it("disables the firewall after an Are you sure? confirmation", async () => {
    const readRules = mockFirewall([rule({ ports: "80" })])
    renderApp(`/servers/${server.id}/network`)

    await screen.findByText("80")
    await userEvent.click(
      screen.getByRole("button", { name: "Disable firewall" }),
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("Are you sure?")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Disable firewall" }),
    )

    await waitFor(() => {
      expect(readRules()).toEqual([])
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname ===
              `/api/v1/servers/${server.id}/firewall`,
        ),
      ).toBe(true)
    })
    const firewallCard = (
      await screen.findByRole("heading", { name: "Firewall" })
    ).closest('[data-slot="card"]') as HTMLElement
    expect(
      await within(firewallCard).findByText("This table has no data."),
    ).toBeInTheDocument()
  })

  it("disables the firewall from advanced mode", async () => {
    const readRules = mockFirewall([rule({ ports: "22" })])
    renderApp(`/servers/${server.id}/network`)

    await screen.findByText("22")
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }))
    await userEvent.click(
      screen.getByRole("button", { name: "Disable firewall" }),
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("Are you sure?")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Disable firewall" }),
    )

    await waitFor(() => {
      expect(readRules()).toEqual([])
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname ===
              `/api/v1/servers/${server.id}/firewall`,
        ),
      ).toBe(true)
    })
    const firewallCard = (
      await screen.findByRole("heading", { name: "Firewall" })
    ).closest('[data-slot="card"]') as HTMLElement
    expect(
      await within(firewallCard).findByText("This table has no data."),
    ).toBeInTheDocument()
  })

  it("edits rule fields inline in advanced mode and saves with Save", async () => {
    const readRules = mockFirewall([rule({ ports: "22" })])
    renderApp(`/servers/${server.id}/network`)

    await screen.findByText("22")
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }))
    expect(screen.getByRole("button", { name: "Advanced" })).toHaveAttribute(
      "aria-pressed",
      "true",
    )
    expect(
      screen.queryByRole("combobox", { name: "Action" }),
    ).not.toBeInTheDocument()
    expect(screen.getByText("Allow")).toBeInTheDocument()
    expect(screen.getByText("TCP")).toBeInTheDocument()

    await userEvent.click(await screen.findByRole("button", { name: "Edit" }))

    const action = await screen.findByRole("combobox", { name: "Action" })
    expect(action).toHaveTextContent("Allow")
    await userEvent.click(action)
    await userEvent.click(await screen.findByRole("option", { name: "Deny" }))

    const source = screen.getByRole("textbox", { name: "Source" })
    await userEvent.clear(source)
    await userEvent.type(source, "10.0.0.0/8")

    const protocol = screen.getByRole("combobox", { name: "Protocol" })
    expect(protocol).toHaveTextContent("TCP")
    await userEvent.click(protocol)
    await userEvent.click(await screen.findByRole("option", { name: "UDP" }))

    expect(panel.calls.some((call) => call.method === "PUT")).toBe(false)

    await userEvent.click(screen.getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(readRules()).toEqual([
        {
          action: "deny",
          source: "10.0.0.0/8",
          destination: "0.0.0.0/0",
          ports: "22",
          protocol: "udp",
        },
      ])
    })
    expect(await screen.findByText("Deny")).toBeInTheDocument()
    expect(
      screen.queryByRole("combobox", { name: "Action" }),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
  })

  it("adds and removes advanced rules before saving the result", async () => {
    const readRules = mockFirewall([
      rule({ ports: "443" }),
      rule({ ports: "8080" }),
    ])
    renderApp(`/servers/${server.id}/network`)

    await screen.findByText("443")
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }))
    await userEvent.click(await screen.findByRole("button", { name: "Edit" }))

    await userEvent.click(
      await screen.findByRole("button", { name: "Add rule" }),
    )
    expect(panel.calls.some((call) => call.method === "PUT")).toBe(false)

    await userEvent.click(
      await screen.findByRole("button", { name: "Actions for 443" }),
    )
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Remove" }),
    )
    expect(panel.calls.some((call) => call.method === "PUT")).toBe(false)

    await userEvent.click(screen.getByRole("button", { name: "Save" }))

    await waitFor(() => {
      expect(readRules()).toEqual([
        rule({ ports: "8080" }),
        rule({ ports: "22" }),
      ])
    })
  })

  it("shows the API refusal when saving a rule fails", async () => {
    mockFirewall([rule({ ports: "22" })])
    panel.on(`PUT /api/v1/servers/${server.id}/firewall/rules`, () =>
      problem(422, "not a port"),
    )
    renderApp(`/servers/${server.id}/network`)

    await screen.findByText("22")
    await userEvent.click(screen.getByRole("button", { name: "Advanced" }))
    await userEvent.click(await screen.findByRole("button", { name: "Edit" }))
    const ports = await screen.findByRole("textbox", { name: "Ports" })
    await userEvent.clear(ports)
    await userEvent.type(ports, "99999")
    await userEvent.click(screen.getByRole("button", { name: "Save" }))

    expect(await screen.findByRole("alert")).toHaveTextContent("not a port")
  })
})
