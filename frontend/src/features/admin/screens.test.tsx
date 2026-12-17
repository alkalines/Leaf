import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import { installPanel, json, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

/// The admin screens behind the admin guard, and the account screen.
let panel: ReturnType<typeof installPanel>

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
}

const plain = {
  ...admin,
  id: "6a1c1f1e-0000-4000-8000-000000000002",
  email: "user@example.com",
  is_admin: false,
}

const node = {
  id: "6a1c1f1e-0000-4000-8000-00000000000a",
  name: "agent",
  hostname: "127.0.0.1",
  port: 7171,
  location: "e2e",
  status: "online",
  last_seen: "2026-12-15T10:00:00Z",
}

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 20, total: items.length },
})

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/acl/me", () =>
    json({ admin: true, resources: ["nodes", "users"] }),
  )
})

describe("the admin node screen", () => {
  it("lists each node with its status and last-seen time", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/nodes", () => json(page([node])))

    renderApp("/admin/nodes")

    expect(await screen.findByText("agent")).toBeInTheDocument()
    expect(screen.getByText("online")).toBeInTheDocument()
    // The last-seen column reads as an age, not as the raw timestamp.
    expect(screen.getByText(/ago|never/)).toBeInTheDocument()
  })

  it("keeps a non-admin out", async () => {
    panel.on("GET /api/v1/users/me", () => json(plain))
    panel.on("GET /api/v1/servers", () => json(page([])))

    renderApp("/admin/nodes")

    // The guard sends them to the dashboard, which never asks for nodes.
    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Dashboard" }),
      ).toBeInTheDocument()
    })
    expect(panel.calls.some((call) => call.url.includes("/api/v1/nodes"))).toBe(
      false,
    )
  })
})

describe("permission-hidden controls", () => {
  it("omits admin sections the account has no grant for", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/acl/me", () =>
      json({ admin: true, resources: ["nodes"] }),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))

    renderApp("/")

    expect(
      await screen.findByRole("link", { name: "Nodes" }),
    ).toBeInTheDocument()
    expect(screen.queryByRole("link", { name: "DNS" })).not.toBeInTheDocument()
  })

  it("sends an administrator without the grant away from the screen", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/acl/me", () =>
      json({ admin: true, resources: ["nodes"] }),
    )
    panel.on("GET /api/v1/servers", () => json(page([])))

    renderApp("/admin/dns")

    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Dashboard" }),
      ).toBeInTheDocument()
    })
    expect(
      panel.calls.some((call) => call.url.includes("/api/v1/dns-servers")),
    ).toBe(false)
  })

  it("surfaces an API refusal as an error on the screen", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/acl/me", () =>
      json({ admin: true, resources: ["nodes"] }),
    )
    panel.on("GET /api/v1/nodes", () => problem(403, "refused"))

    renderApp("/admin/nodes")

    expect(await screen.findByRole("alert")).toHaveTextContent("refused")
  })
})

describe("the admin user screen", () => {
  it("keeps a non-admin out", async () => {
    panel.on("GET /api/v1/users/me", () => json(plain))
    panel.on("GET /api/v1/servers", () => json(page([])))

    renderApp("/admin/users")

    await waitFor(() => {
      expect(
        screen.getByRole("heading", { name: "Dashboard" }),
      ).toBeInTheDocument()
    })
    expect(panel.calls.some((call) => call.url.endsWith("/api/v1/users"))).toBe(
      false,
    )
  })

  it("lists the accounts for an administrator", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    panel.on("GET /api/v1/users", () => json(page([admin, plain])))

    renderApp("/admin/users")

    // The sidebar already shows the signed-in account, so the second email is
    // what proves the table itself rendered.
    expect(await screen.findByText("user@example.com")).toBeInTheDocument()
    expect(screen.getAllByText("admin@example.com").length).toBeGreaterThan(1)
  })
})

const accountRoutes = () => {
  panel.on("GET /api/v1/users/me/sessions", () => json([]))
  panel.on("GET /api/v1/api-credentials", () => json([]))
  panel.on("GET /api/v1/virtai/override", () => json(null))
  panel.on("GET /api/v1/virtai/effective", () =>
    problem(404, "no assistant configured"),
  )
}

describe("the account screen", () => {
  it("changes the password and reports it", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    accountRoutes()
    panel.on(
      "PUT /api/v1/users/me/password",
      () => new Response(null, { status: 204 }),
    )

    renderApp("/account")

    await userEvent.type(
      await screen.findByLabelText("Current password"),
      "old password",
    )
    await userEvent.type(screen.getByLabelText("New password"), "new password")
    await userEvent.click(
      screen.getByRole("button", { name: "Change password" }),
    )

    expect(await screen.findByRole("status")).toHaveTextContent(
      "Password changed.",
    )
  })

  it("shows the 2FA secret and confirms the activation", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    accountRoutes()
    panel.on("POST /api/v1/users/me/two-factor", () =>
      json({
        secret: "JBSWY3DPEHPK3PXP",
        otpauth_uri:
          "otpauth://totp/Leaf:admin@example.com?secret=JBSWY3DPEHPK3PXP",
      }),
    )
    panel.on(
      "POST /api/v1/users/me/two-factor/verifications",
      () => new Response(null, { status: 204 }),
    )

    renderApp("/account")

    await userEvent.click(
      await screen.findByRole("button", { name: "Start activation" }),
    )

    expect(await screen.findByText("JBSWY3DPEHPK3PXP")).toBeInTheDocument()

    await userEvent.type(screen.getByLabelText("Code from the app"), "123456")
    await userEvent.click(
      screen.getByRole("button", { name: "Confirm activation" }),
    )

    await waitFor(() => {
      expect(
        panel.calls.some((call) =>
          call.url.endsWith("/api/v1/users/me/two-factor/verifications"),
        ),
      ).toBe(true)
    })
  })

  it("shows the API error when the current password is wrong", async () => {
    panel.on("GET /api/v1/users/me", () => json(admin))
    accountRoutes()
    panel.on("PUT /api/v1/users/me/password", () =>
      problem(422, "the current password is wrong"),
    )

    renderApp("/account")

    await userEvent.type(
      await screen.findByLabelText("Current password"),
      "wrong",
    )
    await userEvent.type(screen.getByLabelText("New password"), "new password")
    await userEvent.click(
      screen.getByRole("button", { name: "Change password" }),
    )

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the current password is wrong",
    )
  })
})
