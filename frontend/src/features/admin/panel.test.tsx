import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type { PanelSettingsResponse, UserView } from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// Panel Settings saves together, and Limits & Security owns maintenance.
let panel: Panel
const SLOW = { timeout: 30_000 }

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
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

function mockLayoutReads() {
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/users/me", () => json(admin))
}

beforeEach(() => {
  panel = installPanel()
})

describe("the panel settings screen", () => {
  it(
    "saves branding and display settings together without LDAP or update controls",
    { timeout: 60_000 },
    async () => {
      let brandingBody: Record<string, unknown> | undefined
      let settingsBody: Record<string, unknown> | undefined

      mockLayoutReads()
      panel.on("GET /api/v1/settings/branding", () => json(settingsBranding))
      panel.on("GET /api/v1/settings", () => json(runtimeSettings))
      panel.on("GET /api/v1/notices", () => json(page([])))
      panel.on("PATCH /api/v1/settings/branding", async (request) => {
        brandingBody = (await request.json()) as Record<string, unknown>

        return json({ ...settingsBranding, ...brandingBody })
      })
      panel.on("PUT /api/v1/settings", async (request) => {
        settingsBody = (await request.json()) as Record<string, unknown>

        return json({ ...runtimeSettings, ...settingsBody })
      })

      renderApp("/admin/settings")

      expect(
        await screen.findByRole("heading", { name: "Panel Settings" }, SLOW),
      ).toBeInTheDocument()
      const siteName = await screen.findByLabelText("Site name")
      await userEvent.clear(siteName)
      await userEvent.type(siteName, "Leaf 2")
      await userEvent.click(
        screen.getByRole("button", { name: "Save panel settings" }),
      )

      await waitFor(() => {
        expect(brandingBody).toBeDefined()
        expect(settingsBody).toBeDefined()
      }, SLOW)
      expect(brandingBody).toMatchObject({ site_name: "Leaf 2" })
      expect(settingsBody).toMatchObject({
        display_units: "binary",
        display_width: "normal",
        navigation_layout: "side",
        default_language: "en-US",
      })
      expect(
        screen.queryByRole("heading", { name: "LDAP directory" }),
      ).not.toBeInTheDocument()
      expect(
        screen.queryByRole("heading", { name: "Operations" }),
      ).not.toBeInTheDocument()
      expect(
        screen.queryByRole("button", { name: /update/i }),
      ).not.toBeInTheDocument()
      expect(
        panel.calls.some((call) => {
          const path = new URL(call.url).pathname
          return (
            path === "/api/v1/security/ldap" ||
            path.startsWith("/api/v1/panel/")
          )
        }),
      ).toBe(false)
    },
  )
})

describe("the limits and security maintenance toggle", () => {
  it(
    "toggles maintenance without update controls or update requests",
    { timeout: 60_000 },
    async () => {
      let maintenanceBody: Record<string, unknown> | undefined

      mockLayoutReads()
      panel.on("GET /api/v1/settings", () => json(runtimeSettings))
      panel.on("GET /api/v1/security/throttle", () =>
        json({ max_attempts: 5, ban_seconds: 900 }),
      )
      panel.on("GET /api/v1/panel/operations", () =>
        json({
          maintenance: false,
          update_running: false,
          update_entry_enabled: true,
        }),
      )
      panel.on("PUT /api/v1/panel/maintenance", async (request) => {
        maintenanceBody = (await request.json()) as Record<string, unknown>

        return json({
          maintenance: true,
          update_running: false,
          update_entry_enabled: true,
        })
      })

      renderApp("/admin/settings/limits")

      expect(
        await screen.findByRole("heading", { name: "Limits & Security" }, SLOW),
      ).toBeInTheDocument()
      expect(
        screen.queryByRole("button", { name: /update/i }),
      ).not.toBeInTheDocument()
      expect(screen.queryByText("Update running")).not.toBeInTheDocument()
      await userEvent.click(
        await screen.findByLabelText("Maintenance mode", {}, SLOW),
      )

      await waitFor(() => {
        expect(maintenanceBody).toEqual({ enabled: true })
      }, SLOW)
      expect(
        panel.calls.some((call) => {
          const path = new URL(call.url).pathname
          return path.startsWith("/api/v1/panel/update")
        }),
      ).toBe(false)
    },
  )
})
