import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { PanelSettingsResponse, UserView } from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The panel settings screen: update entry visibility, update progress, and
/// database restore confirmation.
let panel: Panel
const SLOW = { timeout: 30_000 }

const rootAdmin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
} satisfies UserView

const panelAdmin = {
  ...rootAdmin,
  roles: [],
  permissions: ["panel view"],
} satisfies UserView

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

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
  attribution: { text: "Leaf", url: "https://example.com", visible: true },
}

const settingsBranding = {
  site_name: "Leaf",
  logo: null,
  favicon: null,
  primary_color: "#0f172a",
  accent_color: "#2563eb",
  default_theme: "system",
  light_enabled: true,
  dark_enabled: true,
  forced_theme: null,
  attribution_visible: true,
  avatar_provider: "initials",
}

const runtimeSettings = {
  general: {
    display_units: "binary",
    display_width: "normal",
    navigation_layout: "side",
    default_language: "en-US",
    client_allocations_enabled: true,
    client_databases_enabled: true,
    client_databases_allow_random: true,
    allocation_creation_enabled: false,
    allocation_port_range: { start: 20000, end: 30000 },
    editable_server_descriptions: true,
    file_edit_limit_bytes: 1048576,
    transfer_batch_timeout_minutes: 60,
  },
  mail: {
    enabled: true,
    account_created: true,
    subuser_added: true,
    subuser_removed: true,
    install_completed: true,
    reinstall_completed: true,
    backup_completed: true,
    restore_completed: true,
    restore_failed: true,
  },
  backup: { backup_throttle_limit: 0, backup_throttle_period_minutes: 0 },
  miscellaneous: {
    avatar_provider: "initials",
    avatar_uploads_enabled: false,
    captcha_enabled: false,
    captcha_provider: "none",
    avatar_providers: ["initials"],
    captcha_providers: ["none"],
  },
  operations: {
    activity_retention_days: 30,
    activity_hide_admin: false,
    webhook_retention_days: 7,
    webhook_timeout_seconds: 10,
    rate_limits: {},
    dashboard_update_entry: true,
  },
  extensions: {
    safe_mode: false,
    development_mode: false,
    import_size_limit_bytes: 1048576,
    hub_url: "",
    hub_username: "",
    hub_token_set: false,
  },
  locks: { read_only: false, demo_mode: false, locked_fields: [] },
} satisfies PanelSettingsResponse

const info = {
  os: "Linux",
  cpu_model: "x86_64",
  cpu_count: 2,
  memory_total_mb: 2048,
  disk_total_gb: 20,
  panel_version: "0.1.0",
  agent_version: "0.1.0",
  node_version: "0.1.0",
  services: [],
}

function updateStatus(overrides: Record<string, unknown> = {}) {
  return {
    current_version: "0.1.0",
    state: null,
    target_version: null,
    steps: [],
    failed_step: null,
    reason: null,
    started_at: null,
    finished_at: null,
    dashboard_entry_enabled: true,
    maintenance_bypass: null,
    ...overrides,
  }
}

function mockPanelReads({
  account = rootAdmin,
  operations = {},
  status = updateStatus(),
}: {
  account?: UserView
  operations?: Record<string, unknown>
  status?: Record<string, unknown>
} = {}) {
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/users/me", () => json(account))
  panel.on("GET /api/v1/settings/branding", () => json(settingsBranding))
  panel.on("GET /api/v1/sso/providers", () => json(page([])))
  panel.on("GET /api/v1/settings", () => json(runtimeSettings))
  panel.on("GET /api/v1/security/ldap", () => json(null))
  panel.on("GET /api/v1/security/throttle", () => json(null))
  panel.on("GET /api/v1/panel/support-access", () => json(null))
  panel.on("GET /api/v1/api-credentials", () => json(page([])))
  panel.on("GET /api/v1/notices", () => json(page([])))
  panel.on("GET /api/v1/email/templates", () => json(page([])))
  panel.on("GET /api/v1/email/settings", () => json(null))
  panel.on("GET /api/v1/hooks", () => json(page([])))
  panel.on("GET /api/v1/panel/hostname", () =>
    json({ hostname: "panel.example.com" }),
  )
  panel.on("GET /api/v1/panel/info", () => json(info))
  panel.on("GET /api/v1/panel/operations", () =>
    json({
      maintenance: false,
      update_running: false,
      update_entry_enabled: true,
      ...operations,
    }),
  )
  panel.on("GET /api/v1/panel/certificate", () => problem(404, "not found"))
  panel.on("GET /api/v1/panel/license", () =>
    json({ valid: true, expires_at: null, limits: {}, warning: null }),
  )
  panel.on("GET /api/v1/panel/cloud-setup", () => problem(404, "not found"))
  panel.on("GET /api/v1/panel/update/status", () => json(status))
}

beforeEach(() => {
  panel = installPanel()
})

describe("the panel settings screen", () => {
  it("hides update controls when the dashboard update entry is disabled", {
    timeout: 60_000,
  }, async () => {
    mockPanelReads({
      operations: { update_entry_enabled: false },
      status: updateStatus({ dashboard_entry_enabled: false }),
    })

    renderApp("/admin/settings")

    expect(
      await screen.findByRole("heading", { name: "Panel Settings" }, SLOW),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(
        panel.calls.some((call) =>
          call.url.includes("/api/v1/panel/update/status"),
        ),
      ).toBe(true)
    }, SLOW)
    expect(
      screen.queryByRole("button", { name: "Check update" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Apply update" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Start update" }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Enable maintenance" }),
    ).toBeInTheDocument()
  })

  it("shows update progress while an update is running", {
    timeout: 60_000,
  }, async () => {
    mockPanelReads({
      operations: { update_running: true },
      status: updateStatus({
        state: "running",
        target_version: "0.2.0",
        started_at: "2026-12-18T10:00:00Z",
        steps: [
          { step: "download", state: "succeeded", reason: null },
          { step: "replace", state: "running", reason: null },
        ],
      }),
    })

    renderApp("/admin/settings")

    expect(
      await screen.findByRole("heading", { name: "Panel Settings" }, SLOW),
    ).toBeInTheDocument()
    expect(
      await screen.findByText("download", undefined, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByText("replace")).toBeInTheDocument()
    expect(screen.getByText(/0\.2\.0/)).toBeInTheDocument()
    expect(screen.getAllByText("running").length).toBeGreaterThan(0)
    expect(screen.getAllByText("succeeded").length).toBeGreaterThan(0)
  })

  it("does not request the root-only update status for a panel administrator", {
    timeout: 60_000,
  }, async () => {
    mockPanelReads({ account: panelAdmin })

    renderApp("/admin/settings")

    expect(
      await screen.findByRole("heading", { name: "Panel Settings" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Check update" }),
    ).toBeInTheDocument()
    expect(
      panel.calls.some((call) =>
        call.url.includes("/api/v1/panel/update/status"),
      ),
    ).toBe(false)
  })

  it("asks for confirmation before restoring the panel database", {
    timeout: 60_000,
  }, async () => {
    mockPanelReads()
    let restored: unknown
    panel.on("POST /api/v1/panel/database/restore", async (request) => {
      restored = await request.json()
      return new Response(null, { status: 204 })
    })

    renderApp("/admin/settings")

    expect(
      await screen.findByRole("heading", { name: "Panel Settings" }, SLOW),
    ).toBeInTheDocument()
    await userEvent.type(
      await screen.findByLabelText("Backup content"),
      "ZHVtcA==",
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Restore database" }),
    )
    const confirm = await screen.findByRole("alertdialog")
    expect(
      panel.calls.some((call) =>
        call.url.includes("/api/v1/panel/database/restore"),
      ),
    ).toBe(false)
    await userEvent.click(
      within(confirm).getByRole("button", { name: "Restore database" }),
    )
    await waitFor(() => {
      expect(restored).toEqual({
        content_base64: "ZHVtcA==",
        confirm: true,
      })
    }, SLOW)
  })
})
