import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

/// The panel-native authentication screens, driven through the real router.
///
/// The guard, the hooks and the generated client are the ones the browser runs;
/// only the network answers are declared here.
let panel: ReturnType<typeof installPanel>

const account = {
  user_id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "owner@example.com",
  display_name: "Owner",
  is_admin: true,
  two_factor_active: false,
  permissions: [],
}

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
}

beforeEach(() => {
  panel = installPanel()

  // next-themes reads the color-scheme media query on mount; jsdom has no
  // implementation, and the theme is irrelevant to these flows.
  window.matchMedia ??= ((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia

  // The auth shell may read public branding and sign-in providers; both are
  // optional on the screen and empty answers keep the test focused.
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/sso/sign-in-providers", () => json(page([])))
  panel.on("POST /api/v1/sso/discovery", () =>
    json({ provider_id: null, organization_id: null, authorize_url: null }),
  )
  panel.on("GET /api/v1/organizations", () =>
    json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
  )
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
})

describe("auth layout", () => {
  it("renders the sign-in card at the standard width", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))

    renderApp("/auth/sign-in")

    const card = (await screen.findByLabelText("Email or username")).closest(
      '[data-slot="card"]',
    )

    expect(card).toHaveClass("w-full", "max-w-sm")
  })

  it("renders the sign-up card at the standard width", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))

    renderApp("/auth/sign-up")

    const card = (await screen.findByLabelText("Email")).closest(
      '[data-slot="card"]',
    )

    expect(card).toHaveClass("w-full", "max-w-sm")
  })
})

describe("login", () => {
  it("lands on the dashboard with the right credentials and remembers the session", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sessions", () => json(account))
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/auth/sign-in")

    await userEvent.type(
      await screen.findByLabelText("Email or username"),
      account.email,
    )
    await userEvent.type(
      await screen.findByLabelText("Password"),
      "correct horse",
    )
    // After the login succeeds the guard reads the session, which is now the
    // account the panel just returned.
    panel.on("GET /api/v1/users/me", () => json(account))

    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
    const loginCall = panel.calls.find(
      (call) => call.method === "POST" && call.url.endsWith("/api/v1/sessions"),
    )
    expect(loginCall).toBeDefined()
    const body = await loginCall?.json()
    expect(body).toMatchObject({
      identifier: account.email,
      password: "correct horse",
      remember_me: true,
    })
    expect(
      panel.calls.some(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/v1/sso/discovery"),
      ),
    ).toBe(false)
  })

  it("accepts a username as the identifier", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sessions", () => json(account))
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/auth/sign-in")

    await userEvent.type(
      await screen.findByLabelText("Email or username"),
      "owner",
    )
    await userEvent.type(
      await screen.findByLabelText("Password"),
      "correct horse",
    )
    panel.on("GET /api/v1/users/me", () => json(account))
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
    const loginCall = panel.calls.find(
      (call) => call.method === "POST" && call.url.endsWith("/api/v1/sessions"),
    )
    expect(loginCall).toBeDefined()
    const body = await loginCall?.json()
    expect(body.identifier).toBe("owner")
  })

  it("shows a generic failure and stays put with a wrong password", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sessions", () =>
      problem(401, "wrong email or password"),
    )

    renderApp("/auth/sign-in")

    await userEvent.type(
      await screen.findByLabelText("Email or username"),
      account.email,
    )
    await userEvent.type(await screen.findByLabelText("Password"), "wrong")
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    const alert = await screen.findByRole("alert")

    // The message names neither field: the panel does not say which was wrong,
    // and the screen repeats what it said.
    expect(alert).toHaveTextContent("wrong email or password")
    expect(screen.getByRole("button", { name: "Sign in" })).toBeInTheDocument()
  })

  it("completes a two-factor challenge after the password step", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sessions", () =>
      json({ methods: ["totp"], token: "challenge-token" }, 202),
    )
    panel.on("POST /api/v1/sessions/verifications", () => json(account))
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/auth/sign-in")

    await userEvent.type(
      await screen.findByLabelText("Email or username"),
      account.email,
    )
    await userEvent.type(
      await screen.findByLabelText("Password"),
      "correct horse",
    )
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    await userEvent.type(
      await screen.findByLabelText("Authentication code"),
      "123456",
    )
    panel.on("GET /api/v1/users/me", () => json(account))
    await userEvent.click(screen.getByRole("button", { name: "Verify" }))

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
    expect(
      panel.calls.some(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith("/api/v1/sessions/verifications"),
      ),
    ).toBe(true)
  })

  it("discovers organization SSO only after choosing Sign in with SSO", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sso/discovery", async (request) => {
      const body = (await request.json()) as { email: string }
      expect(body.email).toBe("member@acme.example.com")

      return json({
        provider_id: "provider-1",
        organization_id: "organization-1",
        authorize_url: "https://idp.acme.example.com/authorize",
      })
    })

    renderApp("/auth/sign-in")

    await userEvent.click(
      await screen.findByRole("button", { name: "Sign in with SSO" }),
    )
    await userEvent.type(
      await screen.findByLabelText("Email"),
      "member@acme.example.com",
    )
    await userEvent.click(screen.getByRole("button", { name: "Continue" }))

    await waitFor(() => {
      expect(
        panel.calls.some(
          (call) =>
            call.method === "POST" &&
            call.url.endsWith("/api/v1/sso/discovery"),
        ),
      ).toBe(true)
    })
    expect(screen.queryByLabelText("Password")).not.toBeInTheDocument()
  })

  it("reports when no organization SSO applies and returns to the password form", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))

    renderApp("/auth/sign-in")

    await userEvent.click(
      await screen.findByRole("button", { name: "Sign in with SSO" }),
    )
    await userEvent.type(await screen.findByLabelText("Email"), account.email)
    await userEvent.click(screen.getByRole("button", { name: "Continue" }))

    expect(
      await screen.findByText("No SSO provider is configured for this email."),
    ).toBeInTheDocument()
    expect(screen.queryByLabelText("Password")).not.toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Back to sign in" }),
    )
    expect(await screen.findByLabelText("Password")).toBeInTheDocument()
  })
})

describe("registration", () => {
  it("creates the account and signs it in", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/users", () => json(account, 201))
    panel.on("POST /api/v1/sessions", () => json(account))
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/auth/sign-up")

    await userEvent.type(await screen.findByLabelText("Email"), account.email)
    await userEvent.type(screen.getByLabelText("Password"), "correct horse")

    panel.on("GET /api/v1/users/me", () => json(account))
    await userEvent.click(
      screen.getByRole("button", { name: "Create account" }),
    )

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
    expect(panel.calls.some((call) => call.url.endsWith("/api/v1/users"))).toBe(
      true,
    )
  })
})

describe("the authenticated area", () => {
  it("sends a visitor with no session to the sign-in screen", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))

    renderApp("/servers")

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Sign in" }),
      ).toBeInTheDocument()
    })
  })
})
