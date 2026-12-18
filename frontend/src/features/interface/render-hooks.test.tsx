import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { act, render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import type { PublicBrandingView, ServerView, UserView } from "@/client"
import { EnableTwoFactorDialog } from "@/components/auth/two-factor/enable-two-factor-dialog"
import { LanguageProvider } from "@/lib/i18n"
import {
  RenderHook,
  type RenderHookPosition,
  RenderHookProvider,
  registerRenderHook,
  resetRenderHooks,
} from "@/lib/render-hooks"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// Full-app tests load the generated route tree on a cold transform cache.
const SLOW = { timeout: 60_000 }

/// Render hooks: named positions in the layout and server screens where an
/// enabled extension contributes content.
let panel: Panel

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  display_name: "Admin",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
} satisfies UserView

const node = {
  id: "6a1c1f1e-0000-4000-8000-00000000000a",
  name: "agent",
  hostname: "127.0.0.1",
  port: 7171,
  location: "e2e",
  status: "online",
  last_seen: "2026-12-15T10:00:00Z",
} satisfies Record<string, unknown>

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
  attribution: {
    text: "Powered by Alkalines Leaf",
    url: "https://example.com",
    visible: true,
  },
} satisfies PublicBrandingView

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

const server = (status: string) =>
  ({
    id: "6a1c1f1e-0000-4000-8000-0000000000b1",
    name: "e2e-server",
    kind: "container",
    cores: 2,
    memory_mb: 1024,
    disk_gb: 10,
    image: "images:alpine/3.22",
    node_id: node.id,
    owner_id: admin.id,
    owner_type: "user",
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
    short_id: "e2esrv01",
    skip_install_scripts: false,
    installed: true,
    docker_labels: {},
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
  }) satisfies ServerView

function contribute(
  extension: string,
  position: RenderHookPosition,
  text: string,
) {
  return registerRenderHook({
    extension,
    position,
    component: () => <span>{text}</span>,
  })
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/servers", () => json(page([])))
  panel.on("GET /api/v1/notices", () => json(page([])))
})

afterEach(() => {
  resetRenderHooks()
})

describe("render hooks", () => {
  it("renders extension content at every layout position in the application shell", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    for (const [position, text] of [
      ["footer-start", "Footer start content"],
      ["footer-end", "Footer end content"],
      ["header-actions", "Header action content"],
      ["header-widgets", "Header widget content"],
      ["page-components", "Page component content"],
    ] as const) {
      expect(contribute("demo", position, text)).toBe(true)
    }

    renderApp("/")

    await screen.findByRole("button", { name: "Account menu" }, SLOW)
    // The shell topbar is the first header; page headers are also banners.
    const [banner] = screen.getAllByRole("banner")
    expect(
      within(banner).getByText("Header action content"),
    ).toBeInTheDocument()
    expect(
      within(banner).getByText("Header widget content"),
    ).toBeInTheDocument()
    expect(
      within(screen.getByRole("main")).getByText("Page component content"),
    ).toBeInTheDocument()

    const start = screen.getByText("Footer start content")
    const end = screen.getByText("Footer end content")
    expect(
      start.compareDocumentPosition(end) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy()
  }, 120_000)

  it("renders extension content at every layout position in the administration shell", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([])))
    for (const [position, text] of [
      ["footer-start", "Admin footer start content"],
      ["footer-end", "Admin footer end content"],
      ["header-actions", "Admin header action content"],
      ["header-widgets", "Admin header widget content"],
      ["page-components", "Admin page component content"],
    ] as const) {
      contribute("demo", position, text)
    }

    renderApp("/admin/nodes")

    await screen.findByRole("navigation", { name: "Administration" }, SLOW)
    // The shell topbar is the first header; page headers are also banners.
    const [banner] = screen.getAllByRole("banner")
    expect(
      within(banner).getByText("Admin header action content"),
    ).toBeInTheDocument()
    expect(
      within(banner).getByText("Admin header widget content"),
    ).toBeInTheDocument()
    expect(
      within(screen.getByRole("main")).getByText(
        "Admin page component content",
      ),
    ).toBeInTheDocument()
    expect(screen.getByText("Admin footer start content")).toBeInTheDocument()
    expect(screen.getByText("Admin footer end content")).toBeInTheDocument()
  }, 120_000)

  it("renders extension content at the server tab and console widget positions", async () => {
    const stopped = server("stopped")
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on(`GET /api/v1/servers/${stopped.id}`, () => json(stopped))
    panel.on(`GET /api/v1/servers/${stopped.id}/power-actions`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/servers/${stopped.id}/access`, () =>
      json({ full_access: true, permissions: [] }),
    )
    panel.on(`GET /api/v1/servers/${stopped.id}/addresses`, () =>
      json(page([])),
    )
    registerRenderHook({
      extension: "demo",
      position: "server-tabs",
      component: ({ serverId }) => <span>Extension tab for {serverId}</span>,
    })
    registerRenderHook({
      extension: "demo",
      position: "console-widgets",
      component: ({ serverId }) => <span>Console widget for {serverId}</span>,
    })

    renderApp(`/servers/${stopped.id}`)

    expect(
      await screen.findByText(`Extension tab for ${stopped.id}`, {}, SLOW),
    ).toBeInTheDocument()

    await userEvent.click(
      await screen.findByRole("tab", { name: "Console" }, SLOW),
    )

    expect(
      await screen.findByText(`Console widget for ${stopped.id}`, {}, SLOW),
    ).toBeInTheDocument()
  }, 120_000)

  it("renders extension content at the form steps position with the active step", async () => {
    panel.on("POST /api/v1/users/me/two-factor", () =>
      json({ secret: "JBSWY3DPEHPK3PXP", otpauth_uri: "otpauth://totp/demo" }),
    )
    registerRenderHook({
      extension: "demo",
      position: "form-steps",
      component: ({ formStep }) => <p>Extension step: {formStep}</p>,
    })
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })

    render(
      <QueryClientProvider client={queryClient}>
        <LanguageProvider>
          <RenderHookProvider>
            <EnableTwoFactorDialog open onOpenChange={() => {}} />
          </RenderHookProvider>
        </LanguageProvider>
      </QueryClientProvider>,
    )

    expect(await screen.findByText("Extension step: start")).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Start activation" }),
    )

    expect(
      await screen.findByText("Extension step: verify"),
    ).toBeInTheDocument()
  })

  it("shows content registered after a hook position mounted", async () => {
    render(
      <RenderHookProvider>
        <RenderHook position="header-actions" />
      </RenderHookProvider>,
    )

    expect(screen.queryByText("Late content")).not.toBeInTheDocument()

    act(() => {
      contribute("demo", "header-actions", "Late content")
    })

    expect(await screen.findByText("Late content")).toBeInTheDocument()
  })

  it("rejects an unknown position and an empty extension identifier", () => {
    expect(
      registerRenderHook({
        extension: "demo",
        position: "not-a-hook" as RenderHookPosition,
        component: () => null,
      }),
    ).toBe(false)
    expect(
      registerRenderHook({
        extension: " ",
        position: "footer-start",
        component: () => null,
      }),
    ).toBe(false)
  })
})
