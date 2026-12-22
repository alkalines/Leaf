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
  await page.getByRole("button", { name: "Sign in", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible()

  // Every administration section the root administrator holds is in the
  // category navigation.
  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin Dashboard" }).click()
  for (const [category, links] of [
    ["Infrastructure", ["Network", "Storage", "Nodes", "Databases"]],
    ["Monitoring", ["Audit Logs", "Health"]],
    ["Servers", ["VMs", "Eggs", "Operating Systems", "Backups"]],
    ["Directory", ["Users", "Organizations"]],
    [
      "Settings",
      [
        "Panel Settings",
        "Authentication",
        "Mail",
        "Backup Settings",
        "Virtualization Settings",
        "Container Settings",
        "Limits & Security",
        "Access Controls",
      ],
    ],
  ] as const) {
    await page.getByRole("button", { name: category }).click()
    for (const name of links) {
      await expect(page.getByRole("link", { name, exact: true })).toBeVisible()
    }
  }

  // Operating Systems: a template created through the screen appears in the
  // grid, with the architecture wire value the API accepts.
  await page
    .getByRole("link", { name: "Operating Systems", exact: true })
    .click()
  await expect(
    page.getByRole("heading", { name: "Operating Systems", exact: true }),
  ).toBeVisible()
  await expect(
    page.getByRole("heading", { name: "OS Templates", exact: true }),
  ).toBeVisible()
  const suffix = Date.now()
  await page.getByRole("button", { name: "Add template" }).click()
  const templateSheet = page.getByRole("dialog")
  await templateSheet.locator("#template-name").fill(`ubuntu-${suffix}.qcow2`)
  await templateSheet.locator("#template-distribution").fill("Ubuntu")
  await templateSheet.locator("#template-version").fill("24.04")
  await templateSheet
    .locator("#template-source")
    .fill("https://example.test/ubuntu.qcow2")
  await templateSheet.getByRole("button", { name: "Add", exact: true }).click()
  await expect(
    page.getByText(`ubuntu-${suffix}.qcow2`, { exact: true }),
  ).toBeVisible()
  await expect(page.getByRole("cell", { name: "x86_64" }).first()).toBeVisible()

  // Storage: a pool created through the screen appears in the table.
  await page.getByRole("link", { name: "Storage", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Storage", exact: true }),
  ).toBeVisible()
  await page.getByRole("button", { name: "Add pool" }).click()
  const poolSheet = page.getByRole("dialog")
  await poolSheet.locator("#pool-name").fill(`local-${suffix}`)
  await poolSheet.locator("#pool-path").fill("/var/lib/leaf")
  await poolSheet.getByRole("button", { name: "Create pool" }).click()
  await expect(
    page.getByRole("cell", { name: `local-${suffix}`, exact: true }),
  ).toBeVisible()

  // A volume in that pool, created through the screen.
  await page.getByRole("button", { name: "Add volume" }).click()
  const volumeSheet = page.getByRole("dialog")
  await volumeSheet.locator("#volume-name").fill(`data-${suffix}`)
  await volumeSheet.locator("#volume-pool").click()
  await page.getByRole("option", { name: `local-${suffix}` }).click()
  await volumeSheet.locator("#volume-size").fill("5")
  await volumeSheet.getByRole("button", { name: "Create volume" }).click()
  await expect(
    page.getByRole("cell", { name: `data-${suffix}`, exact: true }),
  ).toBeVisible()
  // Backups: a panel database backup recorded through the screen.
  await page.getByRole("link", { name: "Backups", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Backups", exact: true }),
  ).toBeVisible()
  await page.getByRole("button", { name: "Record backup" }).click()
  const backupSheet = page.getByRole("dialog")
  await backupSheet
    .locator("#panel-backup-location")
    .fill(`/backups/panel-${suffix}.sql`)
  await backupSheet.getByRole("button", { name: "Record backup" }).click()
  await expect(
    page.getByRole("cell", {
      name: `/backups/panel-${suffix}.sql`,
      exact: true,
    }),
  ).toBeVisible()

  // The remaining parity screens open without an API error.
  for (const [link, heading] of [
    ["Network", "Network"],
    ["Audit Logs", "Audit Logs"],
    ["Health", "Health"],
    ["Databases", "Databases"],
    ["Eggs", "Eggs"],
  ] as const) {
    await page.getByRole("link", { name: link, exact: true }).click()
    await expect(
      page.getByRole("heading", { name: heading, exact: true }).first(),
    ).toBeVisible()
    await expect(page.getByRole("alert")).toHaveCount(0)
  }
})

test("a non-root administrator without a grant sees only the permitted sections", async ({
  page,
}) => {
  // The root administrator creates a role that grants only the media
  // permission, assigns it to a fresh account, and signs in as that account.
  const suffix = Date.now()
  const email = `limited-${suffix}@example.com`
  const password = "correct horse battery staple"

  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(admin.email)
  await page.getByLabel("Password", { exact: true }).fill(admin.password)
  await page.getByRole("button", { name: "Sign in", exact: true }).click()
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
  await page.getByRole("menuitem", { name: "Logout" }).click()
  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(email)
  await page.getByLabel("Password", { exact: true }).fill(password)
  await page.getByRole("button", { name: "Sign in", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible({ timeout: 20_000 })

  // Only the granted category and section are in the administration menu.
  await page.getByRole("button", { name: "Account menu" }).click()
  await page.getByRole("menuitem", { name: "Admin Dashboard" }).click()
  await expect(
    page.getByRole("button", { name: "Infrastructure" }),
  ).toHaveCount(0)
  await expect(page.getByRole("button", { name: "Directory" })).toHaveCount(0)
  await expect(page.getByRole("button", { name: "Monitoring" })).toHaveCount(0)
  await expect(page.getByRole("button", { name: "Settings" })).toHaveCount(0)
  await expect(page.getByRole("button", { name: "Billing" })).toHaveCount(0)
  await expect(
    page.getByRole("link", { name: "Audit Logs", exact: true }),
  ).toHaveCount(0)
  await page.getByRole("button", { name: "Servers" }).click()
  await expect(
    page.getByRole("link", { name: "Operating Systems", exact: true }),
  ).toBeVisible()
  await expect(
    page.getByRole("link", { name: "VMs", exact: true }),
  ).toHaveCount(0)
  await expect(
    page.getByRole("link", { name: "Containers", exact: true }),
  ).toHaveCount(0)
  await expect(
    page.getByRole("link", { name: "Eggs", exact: true }),
  ).toHaveCount(0)

  // The granted screen opens; an ungranted one redirects to the admin overview.
  await page
    .getByRole("link", { name: "Operating Systems", exact: true })
    .click()
  await expect(
    page.getByRole("heading", { name: "Operating Systems", exact: true }),
  ).toBeVisible()

  await page.goto("/admin/dns")
  await expect(
    page.getByRole("heading", { name: "Administration", exact: true }),
  ).toBeVisible()
})

test("the administration navigation stays one row on a narrow screen", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto("/auth/sign-in")
  await page.getByLabel("Email or username").fill(admin.email)
  await page.getByLabel("Password", { exact: true }).fill(admin.password)
  await page.getByRole("button", { name: "Sign in", exact: true }).click()
  await expect(
    page.getByRole("heading", { name: "Dashboard", exact: true }),
  ).toBeVisible({ timeout: 20_000 })

  await page.goto("/admin/settings/limits")
  const nav = page.getByRole("navigation", { name: "Administration" })
  const category = nav.getByRole("button", { name: "Settings" })
  const link = nav.getByRole("link", { name: "Limits & Security" })
  await expect(link).toBeVisible()

  const row = await category.boundingBox()
  expect((await link.boundingBox())?.y).toBeCloseTo(row?.y ?? -1, 0)
  expect((await nav.boundingBox())?.height).toBeLessThan(48)

  await category.click()
  await expect(link).toBeHidden()
  expect((await nav.boundingBox())?.height).toBeLessThan(48)
})
