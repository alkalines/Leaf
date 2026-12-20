import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  BackupHostView,
  BackupView,
  DestinationView,
  HistoryView,
  PanelBackupView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The admin backups screen: unified server backups, backend DB backups, and
/// the dedicated backup settings page.
let panel: Panel
const SLOW = { timeout: 60_000 }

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

const host = {
  id: "host-1",
  name: "local-host",
  schema: "node_local",
  configuration: null,
  nodes: ["node-1"],
  global: false,
} satisfies BackupHostView

const destination = {
  id: "dest-1",
  name: "offsite",
  kind: "s3",
  bucket: "leaf-backups",
  directory: "prod",
  has_credentials: true,
  nodes: ["node-1"],
  endpoint: null,
} satisfies DestinationView

const backup = (overrides: Partial<BackupView>): BackupView => ({
  id: "backup-1",
  server_id: "server-1",
  server_name: "web-1",
  backup_type: "full",
  name: "nightly",
  status: "successful",
  size_bytes: 1024,
  created_at: "2026-12-15T10:00:00Z",
  locked: false,
  orphaned: false,
  scheduled: false,
  ignored_files: [],
  include_configuration: false,
  ...overrides,
})

const historyEntry = {
  server_name: "web-1",
  backup: backup({ id: "backup-1", name: "nightly" }),
} satisfies HistoryView

const orphan = backup({
  id: "orphan-1",
  name: "kept-backup",
  server_id: "deleted-server",
  server_name: "old-web",
  orphaned: true,
})

const panelBackup = {
  created_at: "2026-12-15T11:00:00Z",
  location: "/backups/panel.sql",
  size_bytes: 2048,
} satisfies PanelBackupView

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on("GET /api/v1/users/me", () => json(rootAdmin))
  panel.on("GET /api/v1/backups/servers", () => json(page([])))
  panel.on("GET /api/v1/backups/history", () => json(page([])))
  panel.on("GET /api/v1/backups/panel", () => json(page([])))
  panel.on("GET /api/v1/backup-hosts", () => json(page([])))
  panel.on("GET /api/v1/backups/orphaned", () => json(page([])))
})

describe("the admin backups screen", () => {
  it("submits destination credentials", SLOW, async () => {
    let created: unknown
    panel.on("POST /api/v1/backups/servers", async (request) => {
      created = await request.json()
      return json(
        {
          id: "6a1c1f1e-0000-4000-8000-0000000000b1",
          name: "offsite",
          kind: "s3",
          bucket: "leaf-backups",
          directory: "prod",
          has_credentials: true,
          nodes: [],
          endpoint: null,
        },
        201,
      )
    })

    renderApp("/admin/backups")

    expect(
      await screen.findByRole("heading", { name: "Backups" }, SLOW),
    ).toBeInTheDocument()
    await userEvent.click(
      await screen.findByRole("button", { name: "Add destination" }),
    )
    const dialog = await screen.findByRole("dialog")
    await userEvent.type(within(dialog).getByLabelText("Name"), "offsite")
    await userEvent.type(within(dialog).getByLabelText("Directory"), "prod")
    await userEvent.type(
      within(dialog).getByLabelText("Credentials"),
      "s3-secret",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add destination" }),
    )

    await waitFor(() => {
      expect(created).toMatchObject({
        name: "offsite",
        kind: "local",
        directory: "prod",
        credentials: "s3-secret",
      })
    }, SLOW)
  })

  it(
    "unifies hosts, destinations, history, and orphaned backups without plans",
    SLOW,
    async () => {
      panel.on("GET /api/v1/backup-hosts", () => json(page([host])))
      panel.on("GET /api/v1/backups/servers", () => json(page([destination])))
      panel.on("GET /api/v1/backups/history", () => json(page([historyEntry])))
      panel.on("GET /api/v1/backups/orphaned", () => json(page([orphan])))
      panel.on("GET /api/v1/backups/panel", () => json(page([panelBackup])))

      renderApp("/admin/backups")

      expect(
        await screen.findByRole("heading", { name: "Backups" }, SLOW),
      ).toBeInTheDocument()
      expect(
        await screen.findByRole("heading", { name: "Server backups" }),
      ).toBeInTheDocument()
      expect(
        screen.getByRole("heading", { name: "Backend DB backups" }),
      ).toBeInTheDocument()
      for (const title of [
        "Backup plans",
        "Destinations",
        "Backup history",
        "Backup hosts",
        "Orphaned backups",
      ]) {
        expect(
          screen.queryByRole("heading", { name: title }),
        ).not.toBeInTheDocument()
      }
      for (const text of [
        "local-host",
        "offsite",
        "nightly",
        "kept-backup",
        "/backups/panel.sql",
      ]) {
        expect(await screen.findByText(text)).toBeInTheDocument()
      }
      for (const type of ["Host", "Destination", "Backup", "Orphaned backup"]) {
        expect(screen.getByText(type)).toBeInTheDocument()
      }
      expect(screen.queryByRole("button", { name: "Add plan" })).toBeNull()
      expect(screen.queryByLabelText("Prune age")).toBeNull()
      expect(
        panel.calls.some((call) =>
          ["/api/v1/backups/plans", "/api/v1/backups/settings"].includes(
            new URL(call.url).pathname,
          ),
        ),
      ).toBe(false)
    },
  )

  it("runs row actions by row type", SLOW, async () => {
    panel.on("GET /api/v1/backup-hosts", () => json(page([host])))
    panel.on("GET /api/v1/backups/servers", () => json(page([destination])))
    panel.on("GET /api/v1/backups/history", () => json(page([historyEntry])))
    panel.on("GET /api/v1/backups/orphaned", () => json(page([orphan])))
    panel.on("POST /api/v1/backups/servers/dest-1/test", () =>
      json({ reachable: true, reason: null }),
    )
    panel.on(
      "DELETE /api/v1/backup-hosts/host-1",
      () => new Response(null, { status: 204 }),
    )
    panel.on("POST /api/v1/backups/orphan-1/create-server", () => json({}, 202))

    renderApp("/admin/backups")

    await screen.findByText("offsite", undefined, SLOW)
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for offsite" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Test" }))
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname ===
              "/api/v1/backups/servers/dest-1/test",
        ),
      ).toBe(true)
    }, SLOW)

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for local-host" }),
    )
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))
    const hostConfirm = await screen.findByRole("alertdialog")
    await userEvent.click(
      within(hostConfirm).getByRole("button", { name: "Delete" }),
    )
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "DELETE" &&
            new URL(call.url).pathname === "/api/v1/backup-hosts/host-1",
        ),
      ).toBe(true)
    }, SLOW)

    await userEvent.click(
      screen.getByRole("button", { name: "Actions for kept-backup" }),
    )
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Create server" }),
    )
    const dialog = await screen.findByRole("dialog")
    await userEvent.type(
      within(dialog).getByLabelText("Target node id for restored servers"),
      "node-1",
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Create server" }),
    )
    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            new URL(call.url).pathname ===
              "/api/v1/backups/orphan-1/create-server",
        ),
      ).toBe(true)
    }, SLOW)
  })

  it(
    "saves backup settings from the Settings category page",
    SLOW,
    async () => {
      let saved: unknown
      panel.on("GET /api/v1/backups/settings", () =>
        json({
          prune_age_seconds: 300,
          random_host_selection: true,
          throttle: { limit: 5, period_seconds: 60 },
        }),
      )
      panel.on("PUT /api/v1/backups/settings", async (request) => {
        saved = await request.json()
        return json({
          prune_age_seconds: 600,
          random_host_selection: false,
          throttle: { limit: 2, period_seconds: 30 },
        })
      })

      renderApp("/admin/settings/backups")

      expect(
        await screen.findByRole("heading", { name: "Backup Settings" }, SLOW),
      ).toBeInTheDocument()
      const pruneAge = await screen.findByLabelText("Prune age")
      expect(pruneAge).toHaveValue(300)
      await userEvent.clear(pruneAge)
      await userEvent.type(pruneAge, "600")
      await userEvent.click(screen.getByLabelText("Random host selection"))
      const limit = screen.getByLabelText("Throttle limit")
      await userEvent.clear(limit)
      await userEvent.type(limit, "2")
      const period = screen.getByLabelText("Throttle period")
      await userEvent.clear(period)
      await userEvent.type(period, "30")
      await userEvent.click(
        screen.getByRole("button", { name: "Save backup settings" }),
      )

      await waitFor(() => {
        expect(saved).toMatchObject({
          prune_age_seconds: 600,
          random_host_selection: false,
          throttle_limit: 2,
          throttle_period_seconds: 30,
        })
      }, SLOW)
    },
  )
})
