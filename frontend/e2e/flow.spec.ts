import { expect, test } from "@playwright/test"

// The flow waits on the worker heartbeat and provisioning, which can take
// longer than Playwright's default test budget on a busy machine.
test.setTimeout(120_000)

/// The full flow through the interface: sign in as the administrator the API
/// suite left behind, register a node, watch the worker's heartbeat turn it
/// online, then sign up as a plain user, create a server, and follow it to
/// running.
///
/// The stack is the one `just e2e` brings up: a clean database, the mock agent,
/// the API and the worker, with the Vite dev server proxying `/api` to it. The
/// API suite runs first against the same database and leaves the first account
/// behind, which is the administrator this suite signs in as; the runner waits
/// for that suite before starting this one.
const admin = {
  email: "owner@example.com",
  password: "correct horse battery staple",
}

test("an administrator brings a node online and a user runs a server on it", async ({
  page,
}) => {
  const suffix = Date.now()
  const ownerEmail = `owner-${suffix}@example.com`
  const password = "correct horse battery staple"

  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(admin.email)
  await page.getByRole("button", { name: "Continue" }).click()
  await page.getByLabel("Password", { exact: true }).fill(admin.password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()

  // A node, which the worker's heartbeat turns online. The name is the
  // certificate the mock agent serves; the hostname is the container the panel
  // resolves to itself, which the stack writes for this suite.
  const nodeHostname = process.env.E2E_NODE_HOSTNAME ?? "agent"
  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin Dashboard" }).click()
  await page.getByRole("button", { name: "Infrastructure" }).click()
  await page.getByRole("link", { name: "Nodes", exact: true }).click()
  await page.getByRole("button", { name: "Add node" }).click()
  const nodeSheet = page.getByRole("dialog")
  await nodeSheet.locator("#create-node-name").fill("agent")
  await nodeSheet.locator("#create-node-hostname").fill(nodeHostname)
  await nodeSheet.locator("#create-node-port").fill("7171")
  await nodeSheet.locator("#create-node-location").fill("e2e")
  await nodeSheet.getByRole("button", { name: "Register" }).click()

  // The status comes from the API, so this waits on the worker, not the page.
  await expect(page.getByRole("cell", { name: "online" })).toBeVisible({
    timeout: 60_000,
  })

  // A free allocation, since creating a server needs one.
  await page.getByRole("link", { name: "agent", exact: true }).click()
  await page.getByRole("button", { name: "Add allocation" }).click()
  const allocationSheet = page.getByRole("dialog")
  await allocationSheet.locator("#allocation-ip").fill("10.0.0.11")
  await allocationSheet.locator("#allocation-port").fill("25565")
  await allocationSheet.getByRole("button", { name: "Add allocation" }).click()
  await expect(
    page.getByRole("cell", { name: "10.0.0.11:25565", exact: true }),
  ).toBeVisible()

  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Logout" }).click()

  // The account that owns the server, registered through the screen.
  await page.goto("/auth/sign-up")
  await page.getByLabel("Email").fill(ownerEmail)
  await page.getByLabel("Password", { exact: true }).fill(password)
  await page.getByRole("button", { name: "Create account" }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()

  await page.getByRole("button", { name: "Servers", exact: true }).click()
  await page.getByRole("link", { name: "Containers", exact: true }).click()
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("browser-server")
  await page.getByRole("button", { name: "Create" }).click()

  await expect(page.getByRole("cell", { name: "running" })).toBeVisible({
    timeout: 60_000,
  })
})
