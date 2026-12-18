import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  NodeView,
  OrganizationView,
  PublicBrandingView,
  ServerView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The shared application shell: the sidebar organization switcher, the
/// icon-only topbar user menu, and the dedicated administration shell.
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

const member = {
  ...admin,
  id: "6a1c1f1e-0000-4000-8000-000000000002",
  email: "member@example.com",
  is_admin: false,
  roles: [],
  permissions: [],
} satisfies UserView

const organization = {
  id: "6a1c1f1e-0000-4000-8000-0000000000d1",
  name: "Acme",
  slug: "acme",
  logo: null,
} satisfies OrganizationView

const node = {
  id: "6a1c1f1e-0000-4000-8000-00000000000a",
  name: "agent",
  hostname: "127.0.0.1",
  port: 7171,
  location: "e2e",
  status: "online",
  last_seen: "2026-12-15T10:00:00Z",
  kinds: [],
  memory_total_mb: 0,
  disk_total_gb: 0,
  cpu_cores: 0,
  allocated_cpu_cores: 0,
  allocated_memory_mb: 0,
  allocated_disk_gb: 0,
  software_versions: {},
  cpu_overallocate_percent: 0,
  memory_overallocate_percent: 0,
  disk_overallocate_percent: 0,
  scheme: "https",
  behind_proxy: false,
  daemon_listen_port: 8080,
  daemon_connect_port: 8080,
  daemon_sftp_port: 2022,
  base_directory: "/var/lib/leaf",
  upload_size_bytes: 0,
  public: true,
  tags: [],
} satisfies NodeView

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
    id: `server-${status}`,
    name: `server-${status}`,
    status,
  }) as ServerView

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () => json(page([organization])))
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: organization.id }),
  )
  panel.on("GET /api/v1/servers", () => json(page([])))
  panel.on("GET /api/v1/notices", () => json(page([])))
})

describe("the normal application shell", () => {
  it("puts the organization switcher in the sidebar and the user icon in the topbar", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    renderApp("/")

    const switcher = await screen.findByRole(
      "button",
      { name: "Switch organization" },
      { timeout: 30_000 },
    )
    await waitFor(() => {
      expect(switcher).toHaveTextContent("Acme")
    })

    const main = screen.getByRole("navigation", { name: "Main" })
    expect(
      within(main).queryByRole("link", { name: "Dashboard" }),
    ).not.toBeInTheDocument()
    expect(screen.getByRole("link", { name: "Leaf" })).toHaveAttribute(
      "href",
      "/",
    )
    expect(
      screen.queryByRole("link", { name: "Admin dashboard" }),
    ).not.toBeInTheDocument()

    const account = screen.getByRole("button", { name: "Account menu" })
    expect(account).not.toHaveTextContent(admin.email)

    await userEvent.click(account)

    for (const name of [
      "Account",
      "Security",
      "Appearance",
      "Organizations",
      "Admin dashboard",
      "Sign out",
    ]) {
      expect(screen.getByRole("menuitem", { name })).toBeInTheDocument()
    }

    const labels = screen
      .getAllByRole("menuitem")
      .map((item) => item.textContent ?? "")
    const themeIndex = labels.findIndex((label) => label.includes("Theme"))
    const adminIndex = labels.findIndex((label) =>
      label.includes("Admin dashboard"),
    )
    const apiKeysIndex = labels.findIndex((label) => label.includes("API keys"))
    expect(themeIndex).toBeLessThan(adminIndex)
    expect(adminIndex).toBeLessThan(apiKeysIndex)
  })

  it("summarizes the dashboard with stat cards and an empty state", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))
    panel.on("GET /api/v1/notices", () =>
      json(
        page([
          { id: "n1", title: "Maintenance", body: "Soon", active: true },
          { id: "n2", title: "Old", body: "Past", active: false },
        ]),
      ),
    )

    renderApp("/")

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
    expect(screen.getByText("No servers yet")).toBeInTheDocument()
    expect(
      screen.getByRole("link", { name: "Create a server" }),
    ).toBeInTheDocument()
    expect(screen.getByText("Servers up")).toBeInTheDocument()
    expect(screen.getByText("Errors")).toBeInTheDocument()
    expect(screen.getByText("Notifications")).toBeInTheDocument()
  })

  it("shows an active notice and hides it after dismissal", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))
    let dismissed = false
    panel.on("GET /api/v1/notices", () => {
      const items = dismissed
        ? []
        : [
            {
              id: "n1",
              title: "Maintenance",
              body: "Saturday 02:00 UTC",
              active: true,
            },
          ]

      return json({
        data: items,
        meta: { page: 1, per_page: 20, total: items.length },
      })
    })
    panel.on("POST /api/v1/notices/n1/dismiss", () => {
      dismissed = true

      return json({
        id: "n1",
        title: "Maintenance",
        body: "Saturday 02:00 UTC",
        active: true,
      })
    })

    renderApp("/")

    expect(
      await screen.findByText("Maintenance", {}, { timeout: 30_000 }),
    ).toBeInTheDocument()
    expect(screen.getByText("Saturday 02:00 UTC")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Dismiss" }))

    await waitFor(() => {
      expect(screen.queryByText("Maintenance")).not.toBeInTheDocument()
    })
    expect(
      panel.calls.some(
        (call) =>
          call.method === "POST" &&
          new URL(call.url).pathname === "/api/v1/notices/n1/dismiss",
      ),
    ).toBe(true)
  })

  it("does not offer the administration entry to a regular member", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))

    renderApp("/")

    await userEvent.click(
      await screen.findByRole("button", { name: "Account menu" }),
    )

    expect(
      screen.queryByRole("menuitem", { name: "Admin dashboard" }),
    ).not.toBeInTheDocument()
  })

  it("opens the administration area from the account menu", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/admin/servers", () => json(page([])))
    panel.on("GET /api/v1/nodes", () => json(page([])))
    panel.on("GET /api/v1/alerts", () => json(page([])))

    renderApp("/")

    await userEvent.click(
      await screen.findByRole("button", { name: "Account menu" }),
    )
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Admin dashboard" }),
    )

    expect(
      await screen.findByRole("heading", { name: "Administration" }),
    ).toBeInTheDocument()
  })

  it("applies the installation display width and top navigation layout", async () => {
    panel.on("GET /api/v1/branding", () =>
      json({ ...branding, display_width: "wide", navigation_layout: "top" }),
    )
    panel.on("GET /api/v1/users/me", () => json(member))

    renderApp("/")

    await waitFor(
      () => {
        const nav = screen.getByRole("navigation", { name: "Main" })
        expect(nav.closest("header")).not.toBeNull()
        expect(screen.queryByRole("complementary")).not.toBeInTheDocument()
      },
      { timeout: 30_000 },
    )

    const main = screen.getByRole("main")
    expect(main).toHaveAttribute("data-display-width", "wide")
    expect(main.firstElementChild).toHaveClass("max-w-screen-2xl")
  }, 120_000)
})

describe("the administration shell", () => {
  it("replaces the normal sidebar and organization switcher with admin categories", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const adminNav = await screen.findByRole(
      "navigation",
      { name: "Administration" },
      { timeout: 30_000 },
    )

    expect(
      screen.queryByRole("navigation", { name: "Main" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Switch organization" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("link", { name: "Overview" }),
    ).not.toBeInTheDocument()
    const sidebar = screen.getByRole("complementary")
    expect(within(sidebar).getByRole("link", { name: /Leaf/ })).toHaveAttribute(
      "href",
      "/admin",
    )

    const infrastructure = within(adminNav).getByRole("button", {
      name: "Infrastructure",
    })
    expect(infrastructure).toHaveAttribute("aria-expanded", "true")
    expect(
      within(adminNav).getByRole("link", { name: "Nodes" }),
    ).toHaveAttribute("href", "/admin/nodes")

    // Settings, Platform, and Clustering share one collapsible category.
    const system = within(adminNav).getByRole("button", { name: "System" })
    expect(system).toHaveAttribute("aria-expanded", "false")
    await userEvent.click(system)
    expect(system).toHaveAttribute("aria-expanded", "true")

    for (const [label, href] of [
      ["General Settings", "/admin/settings"],
      ["Platform", "/admin/platform"],
      ["Clustering", "/admin/clustering"],
    ]) {
      expect(
        within(adminNav).getByRole("link", { name: label }),
      ).toHaveAttribute("href", href)
    }

    const media = within(adminNav).getByRole("button", { name: "Media" })
    await userEvent.click(media)
    for (const [label, href] of [
      ["OS Templates", "/admin/media/templates"],
      ["ISOs", "/admin/media/isos"],
      ["Media Groups", "/admin/media/groups"],
    ]) {
      expect(
        within(adminNav).getByRole("link", { name: label }),
      ).toHaveAttribute("href", href)
    }

    expect(
      within(sidebar).getByRole("link", { name: "Back to dashboard" }),
    ).toHaveAttribute("href", "/")
    expect(
      screen.getAllByRole("banner").every(
        (banner) =>
          within(banner).queryByRole("link", {
            name: "Back to dashboard",
          }) === null,
      ),
    ).toBe(true)
  })

  it("shows operational metrics on the administration overview", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/admin/servers", () =>
      json(page([server("running"), server("error")])),
    )
    panel.on("GET /api/v1/nodes", () =>
      json(
        page([
          node,
          { ...node, id: "offline", name: "offline", status: "offline" },
        ]),
      ),
    )
    panel.on("GET /api/v1/alerts", () =>
      json(
        page([
          {
            id: "a1",
            kind: "cpu",
            severity: "critical",
            message: "High CPU",
            raised_at: "2026-12-15T10:00:00Z",
            active: true,
          },
        ]),
      ),
    )
    panel.on("GET /api/v1/notices", () =>
      json(
        page([{ id: "n1", title: "Maintenance", body: "Soon", active: true }]),
      ),
    )

    renderApp("/admin")

    expect(
      await screen.findByRole("heading", { name: "Administration" }),
    ).toBeInTheDocument()
    for (const label of [
      "Servers up",
      "Errors",
      "Nodes online",
      "Active alerts",
      "Notifications",
    ]) {
      expect(await screen.findByText(label)).toBeInTheDocument()
    }
    expect(screen.queryByRole("link", { name: "Nodes Open" })).toBeNull()
  })

  it("filters admin categories by the caller's permissions", async () => {
    const limited = {
      ...member,
      permissions: ["node list"],
    } satisfies UserView

    panel.on("GET /api/v1/users/me", () => json(limited))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const adminNav = await screen.findByRole("navigation", {
      name: "Administration",
    })

    expect(
      await within(adminNav).findByRole("link", { name: "Nodes" }),
    ).toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("button", { name: "Access" }),
    ).not.toBeInTheDocument()

    // Clustering also accepts node list, so System stays reachable but only
    // offers the sections the caller may actually use.
    await userEvent.click(
      within(adminNav).getByRole("button", { name: "System" }),
    )
    expect(
      within(adminNav).getByRole("link", { name: "Clustering" }),
    ).toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("link", { name: "General Settings" }),
    ).not.toBeInTheDocument()
  })

  it("keeps a non-admin out of the administration shell", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))

    renderApp("/admin/nodes")

    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Dashboard" }),
      ).toBeInTheDocument()
    })
    expect(
      screen.queryByRole("navigation", { name: "Administration" }),
    ).not.toBeInTheDocument()
  })
})
