import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  ExtensionSettingsFormView,
  ExtensionsSettingsResponse,
  ExtensionView,
  HubExtensionView,
  UserView,
} from "@/client"
import { ExtensionsScreen } from "@/components/admin/extensions"
import { LanguageProvider } from "@/lib/i18n"
import { installPanel, json, type Panel } from "@/test/panel"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

/// The admin extensions screen: installed extensions, import, settings, and hub.
let panel: Panel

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

function runtimeSettings(extensions: Partial<ExtensionsSettingsResponse> = {}) {
  return {
    extensions: {
      safe_mode: false,
      development_mode: false,
      import_size_limit_bytes: 1048576,
      hub_url: "",
      hub_username: "",
      hub_token_set: false,
      ...extensions,
    },
    locks: { read_only: false, demo_mode: false, locked_fields: [] },
  }
}

const alpha = {
  id: "alpha",
  name: "Alpha",
  author: "Leaf",
  version: "1.0.0",
  description: "Alpha extension",
  category: "extension",
  panels: ["admin"],
  update_source: null,
  status: { state: "enabled", message: null },
  enabled: true,
  load_order: 0,
  settings: {},
  readme: null,
  update_available: null,
} satisfies ExtensionView

const beta = {
  id: "beta",
  name: "Beta",
  author: "Leaf",
  version: "2.0.0",
  description: "Beta language pack",
  category: "language",
  panels: ["panel"],
  update_source: null,
  status: { state: "disabled", message: null },
  enabled: false,
  load_order: 1,
  settings: {},
  readme: null,
  update_available: null,
} satisfies ExtensionView

const hubAlpha = {
  id: "alpha",
  name: "Alpha",
  author: "Leaf",
  version: "1.1.0",
  description: "Alpha extension",
  category: "extension",
  tags: ["tools"],
  checksum: "a".repeat(64),
  download_url: "https://hub.example.test/alpha.zip",
} satisfies HubExtensionView

const hubGamma = {
  id: "gamma",
  name: "Gamma",
  author: "Leaf",
  version: "1.0.0",
  description: "Gamma extension",
  category: "extension",
  tags: ["tools"],
  checksum: "b".repeat(64),
  download_url: "https://hub.example.test/gamma.zip",
} satisfies HubExtensionView

function renderScreen() {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: {
        retry: false,
        staleTime: 0,
      },
    },
  })

  return render(
    <QueryClientProvider client={queryClient}>
      <LanguageProvider>
        <ExtensionsScreen />
      </LanguageProvider>
    </QueryClientProvider>,
  )
}

function called(method: string, path: string): boolean {
  return panel.calls.some(
    (call) => call.method === method && new URL(call.url).pathname === path,
  )
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/users/me", () => json(admin))
  panel.on("GET /api/v1/settings", () => json(runtimeSettings()))
  panel.on("GET /api/v1/extensions", () => json(page([alpha, beta])))
})

describe("the admin extensions screen", () => {
  it("lists installed extensions and runs lifecycle actions", async () => {
    const user = userEvent.setup()
    const updatable = {
      ...alpha,
      update_available: "1.1.0",
    } satisfies ExtensionView
    let orderBody: unknown
    panel.on("GET /api/v1/extensions", () => json(page([updatable, beta])))
    panel.on("POST /api/v1/extensions/alpha/disable", () =>
      json({
        ...updatable,
        enabled: false,
        status: { state: "disabled", message: null },
      }),
    )
    panel.on("POST /api/v1/extensions/beta/enable", () =>
      json({
        ...beta,
        enabled: true,
        status: { state: "enabled", message: null },
      }),
    )
    panel.on("POST /api/v1/extensions/alpha/update-from-source", () =>
      json({ ...updatable, version: "1.1.0", update_available: null }),
    )
    panel.on(
      "DELETE /api/v1/extensions/beta",
      () => new Response(null, { status: 204 }),
    )
    panel.on("PUT /api/v1/extensions/order", async (request) => {
      orderBody = await request.json()
      return json([beta, updatable])
    })

    renderScreen()

    expect(await screen.findByText("Alpha")).toBeInTheDocument()
    expect(screen.getByText("1.0.0")).toBeInTheDocument()
    expect(screen.getByText("update 1.1.0")).toBeInTheDocument()
    expect(screen.getByText("Beta")).toBeInTheDocument()
    expect(screen.getByText("2.0.0")).toBeInTheDocument()
    expect(screen.getByText("language")).toBeInTheDocument()
    expect(screen.getByText("enabled")).toBeInTheDocument()
    expect(screen.getByText("disabled")).toBeInTheDocument()

    await user.click(screen.getByRole("button", { name: "Disable Alpha" }))
    await waitFor(() =>
      expect(called("POST", "/api/v1/extensions/alpha/disable")).toBe(true),
    )

    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Enable Beta" })).toBeEnabled(),
    )
    await user.click(screen.getByRole("button", { name: "Enable Beta" }))
    await waitFor(() =>
      expect(called("POST", "/api/v1/extensions/beta/enable")).toBe(true),
    )

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Update Alpha" }),
      ).toBeEnabled(),
    )
    await user.click(screen.getByRole("button", { name: "Update Alpha" }))
    await waitFor(() =>
      expect(
        called("POST", "/api/v1/extensions/alpha/update-from-source"),
      ).toBe(true),
    )

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Move Alpha down" }),
      ).toBeEnabled(),
    )
    await user.click(screen.getByRole("button", { name: "Move Alpha down" }))
    await waitFor(() => {
      expect(orderBody).toEqual({ ids: ["beta", "alpha"] })
    })

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Uninstall Beta" }),
      ).toBeEnabled(),
    )
    await user.click(screen.getByRole("button", { name: "Uninstall Beta" }))
    await waitFor(() =>
      expect(called("DELETE", "/api/v1/extensions/beta")).toBe(true),
    )
  })

  it("imports an archive file and installs from a URL", async () => {
    const user = userEvent.setup()
    let importedBytes: number[] | undefined
    let importedChecksum: string | null = null
    let installedBody: unknown
    panel.on("GET /api/v1/extensions", () => json(page([])))
    panel.on("POST /api/v1/extensions/import", async (request) => {
      importedBytes = Array.from(new Uint8Array(await request.arrayBuffer()))
      importedChecksum = new URL(request.url).searchParams.get("checksum")
      return json(alpha, 201)
    })
    panel.on("POST /api/v1/extensions/install", async (request) => {
      installedBody = await request.json()
      return json(beta, 201)
    })

    renderScreen()

    const archive = new File([new Uint8Array([80, 75, 3, 4])], "alpha.zip", {
      type: "application/zip",
    })
    await user.upload(
      await screen.findByLabelText("Extension archive"),
      archive,
    )
    await user.type(screen.getByLabelText("Archive checksum"), "deadbeef")
    await user.click(screen.getByRole("button", { name: "Import archive" }))

    await waitFor(() => {
      expect(importedBytes).toEqual([80, 75, 3, 4])
    })
    expect(importedChecksum).toBe("deadbeef")

    await user.type(
      screen.getByLabelText("Install URL"),
      "https://example.test/beta.zip",
    )
    await user.type(screen.getByLabelText("URL checksum"), "cafebabe")
    await user.click(screen.getByRole("button", { name: "Install from URL" }))

    await waitFor(() => {
      expect(installedBody).toEqual({
        url: "https://example.test/beta.zip",
        checksum: "cafebabe",
      })
    })
  })

  it("loads and saves an extension's settings form", async () => {
    const user = userEvent.setup()
    let saved: unknown
    panel.on("GET /api/v1/extensions", () => json(page([alpha])))
    panel.on("GET /api/v1/extensions/alpha/settings", () =>
      json({
        extension: "alpha",
        fields: [
          {
            key: "greeting",
            label: "Greeting",
            default: "hello",
            value: "hi",
          },
        ],
      } satisfies ExtensionSettingsFormView),
    )
    panel.on("PUT /api/v1/extensions/alpha/settings", async (request) => {
      saved = await request.json()
      return json({
        extension: "alpha",
        fields: [
          {
            key: "greeting",
            label: "Greeting",
            default: "hello",
            value: "welcome",
          },
        ],
      } satisfies ExtensionSettingsFormView)
    })

    renderScreen()

    await user.click(
      await screen.findByRole("button", { name: "Settings Alpha" }),
    )
    const greeting = await screen.findByLabelText("Greeting")
    expect(greeting).toHaveValue("hi")
    await user.clear(greeting)
    await user.type(greeting, "welcome")
    await user.click(screen.getByRole("button", { name: "Save settings" }))

    await waitFor(() => {
      expect(saved).toEqual({ values: { greeting: "welcome" } })
    })
  })

  it("browses, searches, installs, and updates hub extensions", async () => {
    const user = userEvent.setup()
    let searchUrl: string | undefined
    panel.on("GET /api/v1/settings", () =>
      json(runtimeSettings({ hub_url: "https://hub.example.test" })),
    )
    panel.on("GET /api/v1/extensions", () => json(page([alpha])))
    panel.on("GET /api/v1/extensions/hub", () =>
      json(page([hubAlpha, hubGamma])),
    )
    panel.on("GET /api/v1/extensions/hub/search", (request) => {
      searchUrl = request.url
      return json(page([hubGamma]))
    })
    panel.on("POST /api/v1/extensions/hub/alpha/update", () =>
      json({ ...alpha, version: "1.1.0" }),
    )
    panel.on("POST /api/v1/extensions/hub/gamma/install", () =>
      json({ ...alpha, id: "gamma", name: "Gamma" }, 201),
    )

    renderScreen()

    expect(await screen.findByText("Gamma")).toBeInTheDocument()
    expect(screen.getByText("1.1.0")).toBeInTheDocument()

    await user.click(
      screen.getByRole("button", { name: "Update Alpha from hub" }),
    )
    await waitFor(() =>
      expect(called("POST", "/api/v1/extensions/hub/alpha/update")).toBe(true),
    )

    await user.type(screen.getByLabelText("Search hub"), "gamma")
    await user.type(screen.getByLabelText("Hub tag"), "tools")
    await user.click(screen.getByRole("button", { name: "Search" }))

    await waitFor(() => {
      expect(searchUrl).toBeDefined()
    })
    const params = new URL(searchUrl ?? "").searchParams
    expect(params.get("search")).toBe("gamma")
    expect(params.get("tag")).toBe("tools")

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Install Gamma from hub" }),
      ).toBeEnabled(),
    )
    await user.click(
      screen.getByRole("button", { name: "Install Gamma from hub" }),
    )
    await waitFor(() =>
      expect(called("POST", "/api/v1/extensions/hub/gamma/install")).toBe(true),
    )
  })
})
