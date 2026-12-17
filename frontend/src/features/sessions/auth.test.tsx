import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The login and registration screens, driven through the real router.
///
/// The guard, the hooks and the client are the ones the browser runs; only the
/// network answers are declared here.
let panel: ReturnType<typeof installPanel>

const account = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "owner@example.com",
  is_admin: true,
  two_factor_active: false,
}

beforeEach(() => {
  panel = installPanel()
})

describe("login", () => {
  it("lands on the dashboard with the right credentials", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sessions/login", () =>
      json({
        status: "authenticated",
        session: { user_id: account.id, email: account.email, is_admin: true },
      }),
    )
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/login")

    await userEvent.type(await screen.findByLabelText("Email"), account.email)
    await userEvent.type(screen.getByLabelText("Password"), "correct horse")
    // After the login succeeds the guard reads the session, which is now the
    // account the panel just returned.
    panel.on("GET /api/v1/users/me", () => json(account))

    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
  })

  it("shows a generic failure and stays put with a wrong password", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/sessions/login", () =>
      problem(401, "wrong email or password"),
    )

    renderApp("/login")

    await userEvent.type(await screen.findByLabelText("Email"), account.email)
    await userEvent.type(screen.getByLabelText("Password"), "wrong")
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    const alert = await screen.findByRole("alert")

    // The message names neither field: the panel does not say which was wrong,
    // and the screen repeats what it said.
    expect(alert).toHaveTextContent("wrong email or password")
    expect(screen.getByRole("button", { name: "Sign in" })).toBeInTheDocument()
  })

  it("asks for the emailed code when the account has the email second factor", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    let attempts = 0
    panel.on("POST /api/v1/sessions/login", () => {
      attempts += 1
      if (attempts === 1) {
        return json({ status: "email_code_required" })
      }
      return json({
        status: "authenticated",
        session: { user_id: account.id, email: account.email, is_admin: true },
      })
    })
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/login")

    await userEvent.type(await screen.findByLabelText("Email"), account.email)
    await userEvent.type(screen.getByLabelText("Password"), "correct horse")
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    const code = await screen.findByLabelText("Email code")
    panel.on("GET /api/v1/users/me", () => json(account))
    await userEvent.type(code, "123456")
    await userEvent.click(screen.getByRole("button", { name: "Sign in" }))

    expect(
      await screen.findByRole("heading", { name: "Dashboard" }),
    ).toBeInTheDocument()
  })
})

describe("registration", () => {
  it("creates the account and signs it in", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))
    panel.on("POST /api/v1/users", () => json(account, 201))
    panel.on("POST /api/v1/sessions/login", () =>
      json({
        status: "authenticated",
        session: { user_id: account.id, email: account.email, is_admin: true },
      }),
    )
    panel.on("GET /api/v1/servers", () =>
      json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
    )

    renderApp("/register")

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
  it("sends a visitor with no session to the login screen", async () => {
    panel.on("GET /api/v1/users/me", () => problem(401, "no session"))

    renderApp("/servers")

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Sign in" }),
      ).toBeInTheDocument()
    })
  })
})
