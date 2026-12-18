import { expect, test } from "@playwright/test"

/// Captures the panel's screens for a review, one screenshot per screen, in the
/// state a person would find them: a fresh panel, one node online, two servers,
/// and one of them running with live stats.
///
/// Not a test of behavior; the behavior suites are `flow.spec.ts` and the
/// component tests. This exists so a change can be looked at.
const shots = "screenshots"
const password = "correct horse battery staple"

test("capture the panel", async ({ page }) => {
  const admin = `admin-${Date.now()}@example.com`

  // The first account of a clean panel administers it.
  await page.goto("/auth/sign-up")
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.screenshot({ path: `${shots}/01-register.png` })

  await page.getByLabel("Email").fill(admin)
  await page.getByLabel("Password", { exact: true }).fill(password)
  await page.getByRole("button", { name: "Create account" }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()

  // A node, which the worker's heartbeat turns online.
  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin Dashboard" }).click()
  await page.getByRole("button", { name: "Infrastructure" }).click()
  await page.getByRole("link", { name: "Nodes", exact: true }).click()
  await page.locator("#node-name").fill("agent")
  await page.locator("#node-hostname").fill("127.0.0.1")
  await page.locator("#node-port").fill("7171")
  await page.locator("#node-location").fill("rack-a")
  await page.getByRole("button", { name: "Register node" }).click()
  await expect(page.getByRole("cell", { name: "online" })).toBeVisible({
    timeout: 60_000,
  })
  await page.screenshot({ path: `${shots}/05-admin-nodes.png` })

  // Two servers: a container and a game server.
  await page
    .getByRole("link", { name: "Back to dashboard", exact: true })
    .click()
  await page.getByRole("link", { name: "Servers", exact: true }).click()
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("web-01")
  await page.getByRole("button", { name: "Create" }).click()
  await expect(page.getByRole("cell", { name: "running" })).toBeVisible({
    timeout: 60_000,
  })

  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("minecraft-01")
  await page.getByLabel("Kind").click()
  await page.getByRole("option", { name: "Game server" }).click()
  await expect(page.getByLabel("Kind")).toContainText("Game server")
  await page.getByRole("button", { name: "Create" }).click()
  await expect(page.getByRole("cell", { name: "minecraft-01" })).toBeVisible()

  // The dialog, open, on the same screen a person meets it.
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("cache-01")
  await page.screenshot({ path: `${shots}/04-servers-dialog.png` })
  await page.getByRole("button", { name: "Close" }).click()

  await page.screenshot({ path: `${shots}/03-servers.png` })

  // The detail screen of the running container: live usage and the spec.
  await page
    .getByRole("row", { name: /web-01/ })
    .getByRole("link", { name: "Open", exact: true })
    .click()
  await expect(page.getByText("Live usage")).toBeVisible()
  // Recharts draws a curve once it has two points, and the stream ticks every
  // 200ms, so this waits for the drawing rather than for a fixed time. The path
  // is not "visible" to Playwright inside a horizontally scrollable box, so what
  // is asserted is the drawing itself: a path with a real coordinate pair.
  await expect
    .poll(
      async () =>
        page
          .locator("path.recharts-line-curve")
          .first()
          .getAttribute("d")
          .then((path) => (path ?? "").includes("C")),
      { timeout: 20_000 },
    )
    .toBe(true)
  await page.screenshot({ path: `${shots}/06-server-detail.png` })

  // The mock provider echoes what it receives, so typing is what puts the
  // console in the state a person sees it: a prompt that answers.
  await page.getByRole("tab", { name: "Console" }).click()
  await page.getByTestId("console").click()
  await page.keyboard.type("help\n")
  await expect
    .poll(async () => (await page.locator(".xterm-rows").textContent()) ?? "", {
      timeout: 20_000,
    })
    .toContain("help")
  // A second line, so the screen shows a console that answers rather than one
  // echo of the last keystroke.
  await page.keyboard.type("status\n")
  await expect
    .poll(async () => (await page.locator(".xterm-rows").textContent()) ?? "", {
      timeout: 20_000,
    })
    .toContain("status")
  await page.screenshot({ path: `${shots}/07-server-console.png` })

  await page.getByRole("link", { name: "Alkalines Leaf", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()
  await page.screenshot({ path: `${shots}/02-dashboard.png` })

  await page.getByRole("link", { name: "Settings", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Settings", exact: true }),
  ).toBeVisible()
  await page.screenshot({ path: `${shots}/08-account.png` })

  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin Dashboard" }).click()
  await page.getByRole("button", { name: "Directory" }).click()
  await page.getByRole("link", { name: "Users", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Users", exact: true }),
  ).toBeVisible()
  await page.screenshot({ path: `${shots}/09-admin-users.png` })
  // A phone, which is where a panel is often opened first.
  await page.setViewportSize({ width: 390, height: 844 })
  await page
    .getByRole("link", { name: "Back to dashboard", exact: true })
    .click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()
  await page.screenshot({ path: `${shots}/10-dashboard-phone.png` })
})
