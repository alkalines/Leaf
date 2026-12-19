import { expect, test } from "@playwright/test"

/// The parity administration screens and the permission-hidden navigation.
///
/// Runs against the stack `just e2e` brings up, after `api.rs` and
/// `flow.spec.ts` have left the administrator `owner@example.com` behind. This
/// suite does not register the node; the flow spec already did, and it is
/// online by the time this suite signs in.
const admin = {
  email: "owner@example.com",
  password: "correct horse battery staple",
}

test("an administrator manages media, storage, backups, and sees the parity sections", async ({
  page,
}) => {
  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(admin.email)
  await page.getByLabel("Password", { exact: true }).fill(admin.password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()

  // Every administration section the root administrator holds is in the
  // category navigation.
  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin dashboard" }).click()
  for (const [category, links] of [
    [
      "Infrastructure",
      ["Nodes", "Servers", "Storage", "Network", "DNS", "Firewall", "Backups"],
    ],
    ["Access", ["Users", "Access Control", "Organizations"]],
    ["Operations", ["Operations", "Audit Logs"]],
    ["Media", ["OS Templates", "ISOs", "Media Groups"]],
    ["System", ["General Settings", "Platform", "Clustering", "Panel"]],
  ] as const) {
    await page.getByRole("button", { name: category }).click()
    for (const name of links) {
      await expect(page.getByRole("link", { name, exact: true })).toBeVisible()
    }
  }

  // Media: a template created through the screen appears in the table, with the
  // architecture wire value the API accepts.
  await page.getByRole("link", { name: "OS Templates", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "OS Templates", exact: true }),
  ).toBeVisible()
  const suffix = Date.now()
  await page.locator("#template-name").fill(`ubuntu-${suffix}.qcow2`)
  await page.locator("#template-distribution").fill("Ubuntu")
  await page.locator("#template-version").fill("24.04")
  await page
    .locator("#template-source")
    .fill("https://example.test/ubuntu.qcow2")
  await page.getByRole("button", { name: "Add template" }).click()
  await expect(
    page.getByRole("cell", { name: `ubuntu-${suffix}.qcow2` }),
  ).toBeVisible()
  await expect(page.getByRole("cell", { name: "x86_64" }).first()).toBeVisible()

  // Storage: a pool created through the screen appears in the table.
  await page.getByRole("link", { name: "Storage", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Storage", exact: true }),
  ).toBeVisible()
  await page.locator("#pool-name").fill(`local-${suffix}`)
  await page.locator("#pool-path").fill("/var/lib/leaf")
  await page.getByRole("button", { name: "Create pool" }).click()
  await expect(
    page.getByRole("cell", { name: `local-${suffix}` }),
  ).toBeVisible()

  // A volume in that pool, created through the screen.
  await page.locator("#volume-name").fill(`data-${suffix}`)
  await page.locator("#volume-pool").click()
  await page.getByRole("option", { name: `local-${suffix}` }).click()
  await page.locator("#volume-size").fill("5")
  await page.getByRole("button", { name: "Create volume" }).click()
  await expect(page.getByRole("cell", { name: `data-${suffix}` })).toBeVisible()

  // Backups: a panel database backup recorded through the screen.
  await page.getByRole("link", { name: "Backups", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Backups", exact: true }),
  ).toBeVisible()
  await page
    .locator("#panel-backup-location")
    .fill(`/backups/panel-${suffix}.sql`)
  await page.getByRole("button", { name: "Record backup" }).click()
  await expect(
    page.getByRole("cell", { name: `/backups/panel-${suffix}.sql` }),
  ).toBeVisible()

  // Firewall, Network, Operations, and Audit Logs open without an API error.
  for (const [link, heading] of [
    ["Firewall", "Firewall"],
    ["Network", "Network"],
    ["Operations", "Operations"],
    ["Audit Logs", "Audit Logs"],
  ] as const) {
    await page.getByRole("link", { name: link, exact: true }).click()
    await expect(
      page.getByRole("heading", { name: heading, exact: true }),
    ).toBeVisible()
    await expect(page.getByRole("alert")).toHaveCount(0)
  }
})

test("a non-root administrator without a grant sees only the permitted sections", async ({
  page,
}) => {
  // The root administrator creates a role that grants only the media section,
  // assigns it to a fresh account, and signs in as that account.
  const suffix = Date.now()
  const email = `limited-${suffix}@example.com`
  const password = "correct horse battery staple"

  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(admin.email)
  await page.getByLabel("Password", { exact: true }).fill(admin.password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible({ timeout: 20_000 })

  const role = await page.request.post("/api/v1/roles", {
    data: { name: `media-viewer-${suffix}`, permissions: ["media list"] },
  })
  expect(role.ok()).toBeTruthy()
  const roleId = (await role.json()).id as string

  const created = await page.request.post("/api/v1/users", {
    data: { email, password },
  })
  expect(created.ok()).toBeTruthy()
  const userId = (await created.json()).id as string

  const assigned = await page.request.post(`/api/v1/users/${userId}/roles`, {
    data: { role_id: roleId },
  })
  expect(assigned.ok()).toBeTruthy()

  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Sign out" }).click()
  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(email)
  await page.getByLabel("Password", { exact: true }).fill(password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible({ timeout: 20_000 })

  // Only the granted category and section are in the administration menu.
  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin dashboard" }).click()
  await expect(
    page.getByRole("button", { name: "Infrastructure" }),
  ).toHaveCount(0)
  await expect(page.getByRole("button", { name: "Access" })).toHaveCount(0)
  await expect(page.getByRole("button", { name: "Operations" })).toHaveCount(0)
  await expect(page.getByRole("button", { name: "System" })).toHaveCount(0)
  await page.getByRole("button", { name: "Media" }).click()
  for (const name of ["OS Templates", "ISOs", "Media Groups"]) {
    await expect(page.getByRole("link", { name, exact: true })).toBeVisible()
  }
  await expect(
    page.getByRole("link", { name: "DNS", exact: true }),
  ).toHaveCount(0)

  // The granted screen opens; an ungranted one redirects to the admin overview.
  await page.getByRole("link", { name: "OS Templates", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "OS Templates", exact: true }),
  ).toBeVisible()

  await page.goto("/admin/dns")
  await expect(
    page.getByRole("heading", { name: "Administration", exact: true }),
  ).toBeVisible()
})
