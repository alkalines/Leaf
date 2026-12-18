import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import type { PublicBrandingView, UserView } from "@/client"
import {
  LanguageProvider,
  registerLanguagePack,
  resetLanguagePacks,
  useLanguage,
} from "@/lib/i18n"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// Localization: catalog selection, the signed-in user's language, the
/// installation default for anonymous visitors, and plugin language packs.
let panel: Panel

/// Full-app tests load the generated route tree on a cold transform cache.
const SLOW = { timeout: 60_000 }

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

function account(overrides: Partial<UserView> = {}): UserView {
  return {
    id: "6a1c1f1e-0000-4000-8000-000000000001",
    email: "owner@example.com",
    display_name: "Owner",
    is_admin: false,
    two_factor_active: false,
    email_verified: true,
    externally_managed: false,
    roles: [],
    permissions: [],
    language: null,
    ...overrides,
  }
}

function LocaleProbe() {
  const { locale, setLanguage } = useLanguage()

  return (
    <div>
      <span data-testid="locale">{locale}</span>
      <button type="button" onClick={() => void setLanguage("xx-XX")}>
        Unknown
      </button>
    </div>
  )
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
  resetLanguagePacks()
})

describe("localization", () => {
  it("renders the interface in the signed-in user's language", async () => {
    panel.on("GET /api/v1/users/me", () => json(account({ language: "pt-BR" })))

    renderApp("/")

    const main = await screen.findByRole(
      "navigation",
      { name: "Principal" },
      SLOW,
    )
    expect(
      within(main).getByRole("link", { name: "Servidores" }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole("heading", { name: "Painel" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Menu da conta" }),
    ).toBeInTheDocument()
  })

  it("uses the installation default for an anonymous visitor", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("GET /api/v1/sso/sign-in-providers", () => json(page([])))

    renderApp("/auth/sign-in")

    expect(
      await screen.findByRole("heading", { name: "Sign in" }, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByLabelText("Email or username")).toBeInTheDocument()
  })

  it("rejects an unknown locale and keeps the previous locale", async () => {
    panel.on("GET /api/v1/users/me", () => json(account({ language: "pt-BR" })))
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: 0 } },
    })
    render(
      <QueryClientProvider client={queryClient}>
        <LanguageProvider>
          <LocaleProbe />
        </LanguageProvider>
      </QueryClientProvider>,
    )

    await waitFor(() => {
      expect(screen.getByTestId("locale")).toHaveTextContent("pt-BR")
    }, SLOW)
    await userEvent.click(screen.getByRole("button", { name: "Unknown" }))
    expect(screen.getByTestId("locale")).toHaveTextContent("pt-BR")
  })

  it("uses the installation default language from branding for an anonymous visitor", async () => {
    panel.on("GET /api/v1/branding", () =>
      json({ ...branding, default_language: "pt-BR" }),
    )
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("GET /api/v1/sso/sign-in-providers", () => json(page([])))

    renderApp("/auth/sign-in")

    expect(
      await screen.findByRole("heading", { name: "Entrar" }, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByLabelText("E-mail ou usuário")).toBeInTheDocument()
  })

  it("lists a plugin language pack and applies it when selected", async () => {
    registerLanguagePack({
      code: "es-ES",
      name: "Español",
      catalog: {
        "shell.nav.servers": "Servidores",
        "shell.nav.settings": "Ajustes",
        "settings.profile.title": "Perfil",
      },
    })
    let current = account({ language: "en-US" })
    let patched: unknown = null
    panel.on("GET /api/v1/users/me", () => json(current))
    panel.on("PATCH /api/v1/users/me", async (request) => {
      const body = (await request.json()) as { language?: string | null }
      patched = body
      current = { ...current, language: body.language ?? null }

      return json(current)
    })

    renderApp("/settings/account")

    await screen.findByRole("heading", { name: "Profile" }, SLOW)
    await userEvent.click(
      await screen.findByRole("combobox", { name: "Language" }, SLOW),
    )
    await userEvent.click(
      await screen.findByRole("option", { name: "Español" }, SLOW),
    )

    await waitFor(() => {
      expect(patched).toMatchObject({ language: "es-ES" })
    }, SLOW)
    expect(
      await screen.findByRole("heading", { name: "Perfil" }, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByRole("link", { name: "Servidores" })).toBeInTheDocument()
  })
  it("translates the server detail screen for a pt-BR user", {
    timeout: 60_000,
  }, async () => {
    const serverId = "6a1c1f1e-0000-4000-8000-0000000000c1"
    panel.on("GET /api/v1/users/me", () => json(account({ language: "pt-BR" })))
    panel.on(`GET /api/v1/servers/${serverId}`, () =>
      json({
        id: serverId,
        name: "game-server",
        kind: "game",
        status: "stopped",
        locked: false,
        rescue_enabled: false,
        suspended: false,
        cores: 2,
        memory_mb: 1024,
        disk_gb: 10,
        hostname: null,
        image: "pelican:vanilla",
        tags: [],
        notes: "",
        owner_type: "user",
        owner_id: "owner-1",
        organization_id: null,
        bandwidth_used_bytes: 0,
        bandwidth_limit_gb: 0,
        reinstall_count: 0,
        reinstall_limit: 0,
      }),
    )
    panel.on(`GET /api/v1/servers/${serverId}/power-actions`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/servers/${serverId}/access`, () =>
      json({ full_access: true, permissions: [] }),
    )
    panel.on(`GET /api/v1/servers/${serverId}/addresses`, () => json(page([])))

    renderApp(`/servers/${serverId}`)

    expect(
      await screen.findByRole("heading", { name: "game-server" }, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByRole("tab", { name: "Visão geral" })).toBeInTheDocument()
    expect(screen.getByRole("tab", { name: "Arquivos" })).toBeInTheDocument()
    expect(screen.getByText("Especificação")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "iniciar" })).toBeInTheDocument()
  })

  it("translates an admin screen for a pt-BR user", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/users/me", () =>
      json(
        account({
          language: "pt-BR",
          is_admin: true,
          roles: ["Root Admin"],
          permissions: ["root admin"],
        }),
      ),
    )
    panel.on("GET /api/v1/panel/health", () =>
      json({
        status: "ok",
        checked_at: "2026-12-18T10:00:00Z",
        checks: [
          {
            id: "database",
            title: "Database",
            status: "ok",
            message: "healthy",
          },
        ],
      }),
    )

    renderApp("/admin/health")

    expect(
      await screen.findByRole("heading", { name: "Saúde" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Atualizar verificações" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Verificações" }),
    ).toBeInTheDocument()
  })
  it("translates the admin access screen for a pt-BR user", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/users/me", () =>
      json(
        account({
          language: "pt-BR",
          is_admin: true,
          roles: ["Root Admin"],
          permissions: ["root admin"],
        }),
      ),
    )
    panel.on("GET /api/v1/permissions", () =>
      json({ groups: [{ resource: "node", permissions: ["node list"] }] }),
    )
    panel.on("GET /api/v1/roles", () => json(page([])))
    panel.on("GET /api/v1/users", () => json(page([])))

    renderApp("/admin/access")

    expect(
      await screen.findByRole("heading", { name: "Controle de acesso" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Catálogo de permissões" }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Novo papel" }),
    ).toBeInTheDocument()
  })

  it("translates the admin users screen for a pt-BR user", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/users/me", () =>
      json(
        account({
          language: "pt-BR",
          is_admin: true,
          roles: ["Root Admin"],
          permissions: ["root admin"],
        }),
      ),
    )
    panel.on("GET /api/v1/users", () => json(page([])))
    panel.on("GET /api/v1/roles", () => json(page([])))

    renderApp("/admin/users")

    expect(
      await screen.findByRole("heading", { name: "Usuários" }, SLOW),
    ).toBeInTheDocument()
    expect(screen.getByText("Contas")).toBeInTheDocument()
  })

  it("translates the forgot password screen for an anonymous visitor", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/branding", () =>
      json({ ...branding, default_language: "pt-BR" }),
    )
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("GET /api/v1/sso/sign-in-providers", () => json(page([])))

    renderApp("/auth/forgot-password")

    expect(
      await screen.findByRole("heading", { name: "Esqueceu a senha" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Enviar link de redefinição" }),
    ).toBeInTheDocument()
  })

  it("translates the installer wizard for an anonymous visitor", {
    timeout: 60_000,
  }, async () => {
    panel.on("GET /api/v1/branding", () =>
      json({ ...branding, default_language: "pt-BR" }),
    )
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("GET /api/v1/installer", () =>
      json({
        steps: [{ id: "requirements", title: "Requirements" }],
        languages: ["pt-BR"],
        requirements: { passed: true, missing: [], requirements: [] },
      }),
    )
    panel.on("GET /api/v1/installer/eggs", () => json({ categories: [] }))

    renderApp("/installer")

    expect(
      await screen.findByRole("heading", { name: "Requisitos" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Continuar" }),
    ).toBeInTheDocument()
  })
  it("translates the organization page for a pt-BR user", {
    timeout: 60_000,
  }, async () => {
    const organization = {
      id: "6a1c1f1e-0000-4000-8000-0000000000d1",
      name: "Acme",
      slug: "acme",
      logo: null,
    }
    panel.on("GET /api/v1/users/me", () => json(account({ language: "pt-BR" })))
    panel.on("GET /api/v1/organizations", () => json(page([organization])))
    panel.on("GET /api/v1/organizations/active", () =>
      json({ organization_id: organization.id }),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/members`, () =>
      json(page([])),
    )
    panel.on(`GET /api/v1/organizations/${organization.id}/invitations`, () =>
      json(page([])),
    )

    renderApp("/organization/acme/people")

    expect(
      await screen.findByRole("heading", { name: "Membros" }, SLOW),
    ).toBeInTheDocument()
    expect(
      screen.getByRole("heading", { name: "Convites" }),
    ).toBeInTheDocument()
    expect(
      await screen.findByText("Nenhum convite pendente."),
    ).toBeInTheDocument()
    expect(screen.getByLabelText("Papel")).toBeInTheDocument()
  })
})
