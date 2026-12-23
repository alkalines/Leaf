import { expect, test } from "@playwright/test"
import { writeFileSync } from "node:fs"
import { resolve } from "node:path"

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
  await page.getByRole("button", { name: "Add node" }).click()
  const nodeSheet = page.getByRole("dialog")
  await nodeSheet.locator("#create-node-name").fill("agent")
  await nodeSheet.locator("#create-node-hostname").fill("agent")
  await nodeSheet.locator("#create-node-port").fill("7171")
  await nodeSheet.locator("#create-node-location").fill("rack-a")
  await nodeSheet.getByRole("button", { name: "Register" }).click()

  const listed = await page.request.get("/api/v1/nodes", {
    params: { search: "agent", per_page: 10 },
  })
  expect(listed.ok()).toBeTruthy()
  const nodes = (await listed.json()).data as { id: string; name: string }[]
  const node = nodes.find((candidate) => candidate.name === "agent")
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
    resolve(process.cwd(), "..", "data", "agent-config.yml"),
    deploymentBody.command,
  )

  await expect(page.getByRole("cell", { name: "online" })).toBeVisible({
    timeout: 60_000,
  })
  await page.screenshot({ path: `${shots}/05-admin-nodes.png` })

  // A VM template, so the VM creation dialog has an operating system to pick.
  await page.getByRole("button", { name: "Servers", exact: true }).click()
  await page
    .getByRole("link", { name: "Operating Systems", exact: true })
    .click()
  await page.getByRole("button", { name: "Add template" }).click()
  const templateSheet = page.getByRole("dialog")
  await templateSheet.locator("#template-name").fill("images:ubuntu/24.04")
  await templateSheet.locator("#template-distribution").fill("Ubuntu")
  await templateSheet.locator("#template-version").fill("24.04")
  await templateSheet
    .locator("#template-source")
    .fill("https://example.test/ubuntu.qcow2")
  await templateSheet.getByRole("button", { name: "Add", exact: true }).click()
  await expect(
    page.getByText("images:ubuntu/24.04", { exact: true }),
  ).toBeVisible()

  // A container and a virtual machine, one from each kind list.
  await page
    .getByRole("link", { name: "Back to dashboard", exact: true })
    .click()
  await page.getByRole("button", { name: "Servers", exact: true }).click()
  await page.getByRole("link", { name: "Containers", exact: true }).click()
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("web-01")
  await page.getByRole("button", { name: "Create" }).click()
  await expect(page.getByRole("cell", { name: "running" })).toBeVisible({
    timeout: 60_000,
  })

  await page
    .getByRole("link", { name: "Virtual machines", exact: true })
    .click()
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("vm-01")
  await page.getByLabel("Operating system").click()
  await page.getByRole("option", { name: "images:ubuntu/24.04" }).click()
  await page.getByRole("button", { name: "Create" }).click()
  await expect(page.getByRole("cell", { name: "vm-01" })).toBeVisible()

  // The dialog, open, on the same screen a person meets it.
  await page.getByRole("button", { name: "New server" }).click()
  await page.locator("#name").fill("cache-01")
  await page.screenshot({ path: `${shots}/04-servers-dialog.png` })
  await page.getByRole("button", { name: "Close" }).click()

  await page.getByRole("link", { name: "Containers", exact: true }).click()
  await page.screenshot({ path: `${shots}/03-servers.png` })

  // The detail screen of the running container opens on the console.
  await page.getByRole("button", { name: "Actions for web-01" }).click()
  await page.getByRole("menuitem", { name: "Open" }).click()
  await expect(page.getByRole("heading", { name: "Console" })).toBeVisible()
  await page.screenshot({ path: `${shots}/06-server-detail.png` })

  // Monitoring stacks the mock usage charts and switches its time range.
  await page.getByRole("link", { name: "Monitoring", exact: true }).click()
  await expect(page.getByRole("heading", { name: "Monitoring" })).toBeVisible()
  await expect
    .poll(
      async () =>
        page
          .locator("path.recharts-area-area")
          .first()
          .getAttribute("d")
          .then((path) => (path ?? "").includes("C")),
      { timeout: 20_000 },
    )
    .toBe(true)
  await page.getByRole("button", { name: "Second live view" }).click()
  await page.screenshot({ path: `${shots}/08-server-monitoring.png` })
  await page.getByRole("link", { name: "Console", exact: true }).click()

  // The mock provider echoes what it receives, so typing is what puts the
  // console in the state a person sees it: a prompt that answers.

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
