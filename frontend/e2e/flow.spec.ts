import { expect, test } from "@playwright/test"
import { writeFileSync } from "node:fs"
import { resolve } from "node:path"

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
  request,
}) => {
  const suffix = Date.now()
  const ownerEmail = `owner-${suffix}@example.com`
  const password = "correct horse battery staple"

  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(admin.email)
  await page.getByLabel("Password", { exact: true }).fill(admin.password)
  await page.getByRole("button", { name: "Sign in", exact: true }).click()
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

  // The panel creates the node without a push; the administrator saves the
  // generated config.yml to the shared path the e2e watcher watches, which
  // starts the mock agent from that file.
  const nodes = await page.request.get("/api/v1/nodes", {
    params: { search: "agent", per_page: 10 },
  })
  expect(nodes.ok()).toBeTruthy()
  const listedNodes = (await nodes.json()).data as {
    id: string
    name: string
  }[]
  const node = listedNodes.find((candidate) => candidate.name === "agent")
  if (!node) {
    throw new Error("the registered node agent is listed")
  }
  const deployment = await page.request.get(
    `/api/v1/nodes/${node.id}/deployment`,
  )
  expect(deployment.ok()).toBeTruthy()
  const deploymentBody: unknown = await deployment.json()
  if (
    typeof deploymentBody !== "object" ||
    deploymentBody === null ||
    !("command" in deploymentBody) ||
    typeof deploymentBody.command !== "string"
  ) {
    throw new Error("the node deployment response carries a config.yml")
  }
  writeFileSync(
    resolve(process.cwd(), "..", "data", "e2e-agent-config.yml"),
    deploymentBody.command,
  )

  // The status comes from the API, so this waits on the worker, not the page.
  await expect(page.getByRole("cell", { name: "online" })).toBeVisible({
    timeout: 60_000,
  })

  // The default base directory is not writable by the unprivileged agent in
  // the toolchain container, so give the node a writable base directory and a
  // game-data location named like the mock provider's reported one.
  const configured = await page.request.patch(`/api/v1/nodes/${node.id}`, {
    data: {
      base_directory: "/tmp/leaf-e2e/volumes",
      allowed_storage_parents: ["/"],
      storage_locations: [
        {
          name: "mock",
          kind: "directory",
          path: "/tmp/leaf-e2e/games",
          purpose: "game_data",
        },
      ],
    },
  })
  expect(configured.ok()).toBeTruthy()
  const configuredNode = await configured.json()
  expect(configuredNode.push.pushed, configuredNode.push.error).toBeTruthy()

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

  // A container runs from an egg, and the egg list is permission-gated: the
  // root administrator seeds the egg and the role that reads it before
  // signing out.
  const eggName = `vanilla-${suffix}`
  const egg = await page.request.post("/api/v1/eggs", {
    data: {
      name: eggName,
      docker_images: ["ghcr.io/pelican/vanilla:latest"],
      startup_commands: ["java -jar server.jar"],
    },
  })
  expect(egg.ok()).toBeTruthy()
  const role = await page.request.post("/api/v1/roles", {
    data: { name: `server-creator-${suffix}`, permissions: ["egg list"] },
  })
  expect(role.ok()).toBeTruthy()
  const roleId = (await role.json()).id as string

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

  // The administrator grants the new account the egg-list role from a separate
  // API session, so the page stays signed in as the owner.
  const adminLogin = await request.post("/api/v1/sessions", {
    data: { identifier: admin.email, password: admin.password },
  })
  expect(adminLogin.ok()).toBeTruthy()
  const accounts = await request.get("/api/v1/users", {
    params: { search: ownerEmail, per_page: 10 },
  })
  expect(accounts.ok()).toBeTruthy()
  const listed = (await accounts.json()).data as { id: string; email: string }[]
  const owner = listed.find((account) => account.email === ownerEmail)
  if (!owner) {
    throw new Error(`the owner ${ownerEmail} is listed`)
  }
  const assigned = await request.post(`/api/v1/users/${owner.id}/roles`, {
    data: { role_id: roleId },
  })
  expect(assigned.ok()).toBeTruthy()

  await page.getByRole("button", { name: "Servers", exact: true }).click()
  await page.getByRole("link", { name: "Containers", exact: true }).click()
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("browser-server")
  await page.locator("#egg").click()
  await page.getByRole("option", { name: eggName, exact: true }).click()
  await page.getByRole("button", { name: "Create" }).click()

  await expect(page.getByRole("cell", { name: "running" })).toBeVisible({
    timeout: 60_000,
  })
})
