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
  await page.goto("/login")
  await page.getByLabel("Email").fill(admin.email)
  await page.getByLabel("Password").fill(admin.password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible()

  // Every administration section the root administrator holds is in the menu.
  for (const name of [
    "Nodes",
    "Users",
    "Media",
    "Storage",
    "Network",
    "DNS",
    "Firewall",
    "Backups",
    "Operations",
    "Clustering",
    "Platform",
    "Panel",
    "Security",
  ]) {
    await expect(page.getByRole("link", { name, exact: true })).toBeVisible()
  }

  // Media: a template created through the screen appears in the table, with the
  // architecture wire value the API accepts.
  await page.getByRole("link", { name: "Media", exact: true }).click()
  await expect(page.getByRole("heading", { name: "Media" })).toBeVisible()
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
  await expect(page.getByRole("heading", { name: "Storage" })).toBeVisible()
  await page.locator("#pool-name").fill(`local-${suffix}`)
  await page.locator("#pool-path").fill("/var/lib/leaf")
  await page.getByRole("button", { name: "Create pool" }).click()
  await expect(
    page.getByRole("cell", { name: `local-${suffix}` }),
  ).toBeVisible()

  // A volume in that pool, created through the screen.
  await page.locator("#volume-name").fill(`data-${suffix}`)
  await page.locator("#volume-pool").selectOption({ label: `local-${suffix}` })
  await page.locator("#volume-size").fill("5")
  await page.getByRole("button", { name: "Create volume" }).click()
  await expect(page.getByRole("cell", { name: `data-${suffix}` })).toBeVisible()

  // Backups: a panel database backup recorded through the screen.
  await page.getByRole("link", { name: "Backups", exact: true }).click()
  await expect(page.getByRole("heading", { name: "Backups" })).toBeVisible()
  await page
    .locator("#panel-backup-location")
    .fill(`/backups/panel-${suffix}.sql`)
  await page.getByRole("button", { name: "Record backup" }).click()
  await expect(
    page.getByRole("cell", { name: `/backups/panel-${suffix}.sql` }),
  ).toBeVisible()

  // Firewall, Network, and Operations open without an API error.
  for (const [link, heading] of [
    ["Firewall", "Firewall"],
    ["Network", "Network"],
    ["Operations", "Operations"],
  ] as const) {
    await page.getByRole("link", { name: link, exact: true }).click()
    await expect(page.getByRole("heading", { name: heading })).toBeVisible()
    await expect(page.getByRole("alert")).toHaveCount(0)
  }
})

test("a non-root administrator without a grant sees only the permitted sections", async ({
  page,
}) => {
  // The root administrator creates a non-root administrator with a role that
  // grants only the media resource, and narrows it with an ACL.
  const suffix = Date.now()
  const email = `limited-${suffix}@example.com`
  const password = "correct horse battery staple"

  await page.goto("/login")
  await page.getByLabel("Email").fill(admin.email)
  await page.getByLabel("Password").fill(admin.password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible()

  // A role holding one administrative permission makes the account an
  // administrator; the ACL narrows it to the media resource. `page.request`
  // shares the browser context's session cookie.
  const role = await page.request.post("/api/v1/roles", {
    data: { name: `media-viewer-${suffix}`, permissions: ["view node"] },
  })
  expect(role.ok()).toBeTruthy()
  const roleId = (await role.json()).id as string

  const created = await page.request.post("/api/v1/users", {
    data: { email, password },
  })
  expect(created.ok()).toBeTruthy()
  const userId = (await created.json()).id as string

  const assigned = await page.request.put(`/api/v1/users/${userId}/roles`, {
    data: { roles: [roleId] },
  })
  expect(assigned.ok()).toBeTruthy()

  const acl = await page.request.post("/api/v1/acls", {
    data: { name: `media-only-${suffix}`, resources: ["media"] },
  })
  expect(acl.ok()).toBeTruthy()
  const aclId = (await acl.json()).id as string

  const narrowed = await page.request.post(`/api/v1/acls/${aclId}/assign`, {
    data: { account_id: userId },
  })
  expect(narrowed.ok()).toBeTruthy()

  await page.getByRole("button", { name: "Sign out" }).click()
  await page.goto("/login")
  await page.getByLabel("Email").fill(email)
  await page.getByLabel("Password").fill(password)
  await page.getByRole("button", { name: "Sign in" }).click()
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible()

  // Only the granted section is in the menu; the rest are hidden.
  await expect(
    page.getByRole("link", { name: "Media", exact: true }),
  ).toBeVisible()
  await expect(
    page.getByRole("link", { name: "DNS", exact: true }),
  ).toHaveCount(0)
  await expect(
    page.getByRole("link", { name: "Storage", exact: true }),
  ).toHaveCount(0)
  await expect(
    page.getByRole("link", { name: "Backups", exact: true }),
  ).toHaveCount(0)

  // The granted screen opens; an ungranted one redirects to the dashboard.
  await page.getByRole("link", { name: "Media", exact: true }).click()
  await expect(page.getByRole("heading", { name: "Media" })).toBeVisible()

  await page.goto("/admin/dns")
  await expect(page.getByRole("heading", { name: "Dashboard" })).toBeVisible()
})
