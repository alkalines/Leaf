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

/// The shared application shell: the single sidebar account and organization
/// menu, the administration topbar account menu, and the dedicated
/// administration shell.
let panel: Panel

/// Whether `first` precedes `second` in document order.
function isBefore(first: Element, second: Element): boolean {
  return Boolean(
    first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING,
  )
}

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
  it("keeps one account menu in the sidebar with organizations and account actions", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    renderApp("/")

    const account = await screen.findByRole(
      "button",
      { name: "Account menu" },
      { timeout: 30_000 },
    )
    await waitFor(() => {
      expect(account).toHaveTextContent("Acme")
    })
    expect(
      screen.getAllByRole("button", { name: "Account menu" }),
    ).toHaveLength(1)
    expect(
      screen.queryByRole("button", { name: "Switch organization" }),
    ).not.toBeInTheDocument()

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

    await userEvent.click(account)

    const options = await screen.findAllByRole("menuitemradio")
    expect(options.map((option) => option.textContent)).toEqual([
      expect.stringContaining("Personal"),
      expect.stringContaining("Acme"),
    ])

    for (const name of [
      "Account",
      "Security",
      "Appearance",
      "Organizations",
      "Admin Dashboard",
      "API Keys",
      "Language",
      "Logout",
    ]) {
      expect(
        screen.getByRole("menuitem", { name: new RegExp(name) }),
      ).toBeInTheDocument()
    }

    const items = screen.getAllByRole("menuitem")
    const orderedLabels = [
      "Account",
      "Security",
      "Appearance",
      "Organizations",
      "Admin Dashboard",
      "Theme",
      "API Keys",
      "Language",
      "Logout",
    ]
    let previous = -1
    for (const label of orderedLabels) {
      const index = items.findIndex((item) =>
        (item.textContent ?? "").startsWith(label),
      )
      expect(index, label).toBeGreaterThan(previous)
      previous = index
    }

    const organizations = screen.getByRole("menuitem", {
      name: "Organizations",
    })
    const adminItem = screen.getByRole("menuitem", { name: "Admin Dashboard" })
    const themeItem = items.find((item) =>
      (item.textContent ?? "").startsWith("Theme"),
    )
    if (!themeItem) throw new Error("Theme menu item is missing")
    const language = screen.getByRole("menuitem", { name: /Language/ })
    const logout = screen.getByRole("menuitem", { name: "Logout" })
    const separators = screen.getAllByRole("separator")
    expect(
      separators.some(
        (separator) =>
          isBefore(organizations, separator) && isBefore(separator, adminItem),
      ),
    ).toBe(true)
    expect(
      separators.some(
        (separator) =>
          isBefore(adminItem, separator) && isBefore(separator, themeItem),
      ),
    ).toBe(true)
    expect(
      separators.some(
        (separator) =>
          isBefore(language, separator) && isBefore(separator, logout),
      ),
    ).toBe(true)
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
    expect(screen.queryByText("Servers reporting errors")).toBeNull()
    expect(screen.queryByText("Servers powered off")).toBeNull()
    expect(await screen.findByText("2 total")).toBeInTheDocument()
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
      screen.queryByRole("menuitem", { name: "Admin Dashboard" }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("menuitem", { name: "Leave Admin Dashboard" }),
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
      screen.getByRole("menuitem", { name: "Admin Dashboard" }),
    )

    expect(
      await screen.findByRole("heading", { name: "Administration" }),
    ).toBeInTheDocument()
  })

  it("lists the server kinds under the Servers category", async () => {
    panel.on("GET /api/v1/users/me", () => json(member))

    renderApp("/")

    const main = await screen.findByRole("navigation", { name: "Main" })
    const servers = within(main).getByRole("button", { name: "Servers" })
    await userEvent.click(servers)

    expect(
      within(main).getByRole("link", { name: "Virtual machines" }),
    ).toHaveAttribute("href", "/servers/vms")
    expect(
      within(main).getByRole("link", { name: "Containers" }),
    ).toHaveAttribute("href", "/servers/containers")
    expect(
      within(main).getByRole("link", { name: "Settings" }),
    ).toHaveAttribute("href", "/settings/account")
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
  it("starts the administration content with the page header, without a top bar", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const heading = await screen.findByRole(
      "heading",
      { name: "Nodes", level: 1 },
      { timeout: 30_000 },
    )
    expect(screen.queryByText("Administration")).not.toBeInTheDocument()
    const main = screen.getByRole("main")
    expect(main.querySelector("header")).toBe(heading.closest("header"))
  })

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
    expect(
      within(sidebar).getByRole("button", { name: "Account menu" }),
    ).toBeInTheDocument()
    const brandLink = within(sidebar).getByRole("link", { name: /Leaf/ })
    expect(brandLink).toHaveAttribute("href", "/admin")
    const backLink = within(sidebar).getByRole("link", {
      name: "Back to dashboard",
    })
    expect(backLink).toHaveAttribute("href", "/")
    expect(isBefore(brandLink, backLink)).toBe(true)
    expect(isBefore(backLink, adminNav)).toBe(true)

    const infrastructure = within(adminNav).getByRole("button", {
      name: "Infrastructure",
    })
    expect(infrastructure).toHaveAttribute("aria-expanded", "true")
    for (const [label, href] of [
      ["Network", "/admin/network"],
      ["Storage", "/admin/storage"],
      ["Nodes", "/admin/nodes"],
      ["Databases", "/admin/databases"],
    ]) {
      expect(
        within(adminNav).getByRole("link", { name: label }),
      ).toHaveAttribute("href", href)
    }
    expect(
      within(adminNav).queryByRole("link", { name: "Backups" }),
    ).not.toBeInTheDocument()

    // System and Media are gone; the Settings and Servers categories replace them.
    expect(
      within(adminNav).queryByRole("button", { name: "System" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("button", { name: "Media" }),
    ).not.toBeInTheDocument()

    const monitoring = within(adminNav).getByRole("button", {
      name: "Monitoring",
    })
    expect(monitoring).toHaveAttribute("aria-expanded", "false")
    await userEvent.click(monitoring)
    expect(monitoring).toHaveAttribute("aria-expanded", "true")
    for (const [label, href] of [
      ["Audit Logs", "/admin/audit-logs"],
      ["Health", "/admin/health"],
    ]) {
      expect(
        within(adminNav).getByRole("link", { name: label }),
      ).toHaveAttribute("href", href)
    }

    const settings = within(adminNav).getByRole("button", { name: "Settings" })
    expect(settings).toHaveAttribute("aria-expanded", "false")
    await userEvent.click(settings)
    expect(settings).toHaveAttribute("aria-expanded", "true")
    for (const [label, href] of [
      ["Panel Settings", "/admin/settings"],
      ["Authentication", "/admin/settings/authentication"],
      ["Mail", "/admin/settings/mail"],
      ["Backup Settings", "/admin/settings/backups"],
      ["Virtualization Settings", "/admin/settings/virtualization"],
      ["Container Settings", "/admin/settings/containers"],
      ["Limits & Security", "/admin/settings/limits"],
      ["Access Controls", "/admin/settings/access-controls"],
    ]) {
      expect(
        within(adminNav).getByRole("link", { name: label }),
      ).toHaveAttribute("href", href)
    }

    const servers = within(adminNav).getByRole("button", { name: "Servers" })
    await userEvent.click(servers)
    for (const [label, href] of [
      ["VMs", "/admin/servers/vms"],
      ["Eggs", "/admin/eggs"],
      ["Operating Systems", "/admin/servers/operating-systems"],
      ["Backups", "/admin/backups"],
    ]) {
      expect(
        within(adminNav).getByRole("link", { name: label }),
      ).toHaveAttribute("href", href)
    }

    // Sections without a built screen stay out of the navigation.
    for (const name of [
      "Firewalls",
      "Monitoring",
      "Webhooks",
      "API Credentials",
      "Containers",
    ]) {
      expect(
        within(adminNav).queryByRole("link", { name }),
      ).not.toBeInTheDocument()
    }
    expect(
      within(adminNav).queryByRole("button", { name: "Billing" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("link", { name: "Docker Images" }),
    ).not.toBeInTheDocument()

    const directory = within(adminNav).getByRole("button", {
      name: "Directory",
    })
    await userEvent.click(directory)
    expect(
      within(adminNav).getByRole("link", { name: "Users" }),
    ).toHaveAttribute("href", "/admin/users")
    expect(
      within(adminNav).getByRole("link", { name: "Organizations" }),
    ).toHaveAttribute("href", "/admin/organizations")
    expect(
      within(adminNav).queryByRole("link", { name: "Access Control" }),
    ).not.toBeInTheDocument()

    expect(
      screen.getAllByRole("banner").every(
        (banner) =>
          within(banner).queryByRole("link", {
            name: "Back to dashboard",
          }) === null,
      ),
    ).toBe(true)
  })

  it("searches administration resources from the sidebar", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))
    panel.on("GET /api/v1/search", () =>
      json(
        page([
          { kind: "user", id: admin.id, label: "user@example.com" },
          { kind: "ip-pool", id: "pool-1", label: "public-pool" },
          { kind: "server", id: "server-1", label: "web-1" },
        ]),
      ),
    )
    panel.on("GET /api/v1/users", () => json(page([admin, member])))
    panel.on("GET /api/v1/roles", () => json(page([])))

    renderApp("/admin/nodes")

    const sidebar = await screen.findByRole("complementary", undefined, {
      timeout: 30_000,
    })
    const backLink = within(sidebar).getByRole("link", {
      name: "Back to dashboard",
    })
    const search = within(sidebar).getByRole("searchbox", {
      name: "Search administration",
    })
    const adminNav = within(sidebar).getByRole("navigation", {
      name: "Administration",
    })
    expect(isBefore(backLink, search)).toBe(true)
    expect(isBefore(search, adminNav)).toBe(true)

    await userEvent.type(search, "user")

    await waitFor(() => {
      expect(
        panel.calls.some((call) => {
          const url = new URL(call.url)
          return (
            url.pathname === "/api/v1/search" &&
            url.searchParams.get("q") === "user"
          )
        }),
      ).toBe(true)
    })
    expect(await screen.findByText("public-pool")).toBeInTheDocument()
    expect(screen.getByText("web-1")).toBeInTheDocument()

    await userEvent.click(
      await screen.findByRole("button", { name: /user@example\.com/ }),
    )

    expect(
      await screen.findByRole("heading", { name: "Users" }),
    ).toBeInTheDocument()
  })

  it("keeps the active category collapsed after it is toggled closed", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    const adminNav = await screen.findByRole(
      "navigation",
      { name: "Administration" },
      { timeout: 30_000 },
    )
    const infrastructure = within(adminNav).getByRole("button", {
      name: "Infrastructure",
    })
    expect(infrastructure).toHaveAttribute("aria-expanded", "true")
    await userEvent.click(
      within(adminNav).getByRole("button", { name: "Settings" }),
    )
    expect(
      within(adminNav).getByRole("button", { name: "Settings" }),
    ).toHaveAttribute("aria-expanded", "true")

    await userEvent.click(infrastructure)

    expect(infrastructure).toHaveAttribute("aria-expanded", "false")
  })

  it("marks only the active settings section in the administration navigation", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))

    renderApp("/admin/settings/containers")

    const adminNav = await screen.findByRole(
      "navigation",
      { name: "Administration" },
      { timeout: 30_000 },
    )
    const settingsButton = within(adminNav).getByRole("button", {
      name: "Settings",
    })
    if (settingsButton.getAttribute("aria-expanded") === "false") {
      await userEvent.click(settingsButton)
    }

    expect(
      within(adminNav).getByRole("link", { name: "Panel Settings" }),
    ).not.toHaveAttribute("data-status", "active")
    expect(
      within(adminNav).getByRole("link", { name: "Container Settings" }),
    ).toHaveAttribute("data-status", "active")
  })

  it("does not load extension points or extension screens", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    await screen.findByRole(
      "navigation",
      { name: "Administration" },
      { timeout: 30_000 },
    )
    expect(
      panel.calls.some((call) => call.url.includes("/extensions/points")),
    ).toBe(false)
  })

  it("leaves the administration area from the account menu", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    await userEvent.click(
      await screen.findByRole("button", { name: "Account menu" }),
    )

    expect(
      screen.queryByRole("menuitem", { name: "Admin Dashboard" }),
    ).not.toBeInTheDocument()
    const leave = screen.getByRole("menuitem", {
      name: "Leave Admin Dashboard",
    })
    expect(leave).toHaveAttribute("href", "/")
    await userEvent.click(leave)
    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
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
    expect(screen.queryByText("Servers reporting errors")).toBeNull()
    const notifications = screen
      .getByText("Notifications")
      .closest('[data-slot="stat-card"]')
    expect(notifications?.querySelector(".text-primary")).toBeNull()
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
      within(adminNav).queryByRole("link", { name: "Audit" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("button", { name: "Directory" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("button", { name: "Servers" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("button", { name: "Billing" }),
    ).not.toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("link", { name: "Audit Logs" }),
    ).not.toBeInTheDocument()

    // Node list also reaches Virtualization Settings, so Settings stays
    // reachable with only the permitted section.
    await userEvent.click(
      within(adminNav).getByRole("button", { name: "Settings" }),
    )
    expect(
      within(adminNav).getByRole("link", { name: "Virtualization Settings" }),
    ).toBeInTheDocument()
    expect(
      within(adminNav).queryByRole("link", { name: "Panel Settings" }),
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
