import { screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it } from "vitest"
import type {
  FileEntryView,
  PublicBrandingView,
  ServerView,
  UserView,
} from "@/client"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { renderApp } from "@/test/render"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

let panel: Panel

const SLOW = { timeout: 60_000 }

const admin = {
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "admin@example.com",
  is_admin: true,
  two_factor_active: false,
  roles: ["Root Admin"],
  permissions: ["root admin"],
  email_verified: true,
  externally_managed: false,
} satisfies UserView

const subuser = {
  ...admin,
  id: "6a1c1f1e-0000-4000-8000-000000000002",
  email: "reader@example.com",
  is_admin: false,
  roles: [],
  permissions: [],
} satisfies UserView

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
  attribution: { text: "Leaf", url: "https://example.com", visible: true },
} satisfies PublicBrandingView

const server = {
  id: "6a1c1f1e-0000-4000-8000-0000000000b1",
  name: "game-server",
  kind: "game",
  status: "running",
  owner_id: admin.id,
  owner_type: "user",
  short_id: "game0001",
  skip_install_scripts: false,
  installed: true,
  docker_labels: {},
  node_id: "node-1",
  cores: 2,
  memory_mb: 1024,
  disk_gb: 10,
  image: "ghcr.io/leaf/vanilla:1",
  notes: "",
  tags: [],
  locked: false,
  rescue_enabled: false,
  suspended: false,
  reinstall_limit: 0,
  reinstall_count: 0,
  bandwidth_limit_gb: 0,
  bandwidth_used_bytes: 0,
  bandwidth_suspended: false,
  speed_cap_upload_mbps: 0,
  speed_cap_download_mbps: 0,
  speed_cap_interface_mbps: 0,
  vnc_keymap: "en-us",
  swap_mb: 0,
  io_weight: 500,
  cpu_percent: 0,
  oom_killer: true,
  database_limit: 0,
  allocation_limit: 0,
  backup_limit: 0,
  advanced: {
    boot_order: ["disk"],
    cpu_mode: "host",
    cpu_pinning: [],
    cpu_topology: null,
    disk_cache: "none",
    io_mode: "threads",
    iops_limit: null,
    disk_bandwidth_limit_mbps: null,
    memory_overcommit_percent: 100,
    mac_anti_spoofing: false,
    numa: false,
    numa_node: null,
  },
} satisfies ServerView

const file = {
  path: "/server.properties",
  name: "server.properties",
  kind: "file",
  is_dir: false,
  size_bytes: 64,
  permissions: "0644",
  modified_at_unix_ms: 0,
  editable: true,
} satisfies FileEntryView

function openFiles(viewer: UserView, access: unknown) {
  panel.on("GET /api/v1/users/me", () => json(viewer))
  panel.on(`GET /api/v1/servers/${server.id}/access`, () => json(access))
  renderApp(`/servers/${server.id}/files`)
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/branding", () => json(branding))
  panel.on("GET /api/v1/organizations", () =>
    json({ data: [], meta: { page: 1, per_page: 20, total: 0 } }),
  )
  panel.on("GET /api/v1/organizations/active", () =>
    json({ organization_id: null }),
  )
  panel.on(`GET /api/v1/servers/${server.id}`, () => json(server))
  panel.on(`GET /api/v1/servers/${server.id}/power-actions`, () =>
    json(page([])),
  )
  panel.on(`GET /api/v1/servers/${server.id}/addresses`, () => json(page([])))
})

describe("the server Files page", () => {
  it(
    "lists files and uploads one from a FormSheet",
    {
      timeout: 180_000,
    },
    async () => {
      let uploaded = ""
      let signedBody: unknown
      panel.on(`GET /api/v1/servers/${server.id}/files`, () =>
        json(page([file])),
      )
      panel.on(
        `POST /api/v1/servers/${server.id}/files/signed-url`,
        async (request) => {
          signedBody = await request.json()

          return json({
            url: "https://node.example.com:7172/v1/files/fake-1/upload?path=%2Fmotd.txt&ticket=t1",
            expires_at: "2026-12-22T13:00:00Z",
          })
        },
      )
      panel.on("POST /v1/files/fake-1/upload", async (request) => {
        uploaded = await request.text()

        return json({ entry: file }, 201)
      })
      openFiles(admin, { full_access: true, permissions: [] })

      expect(
        await screen.findByRole("heading", { name: "Files", level: 1 }, SLOW),
      ).toBeInTheDocument()
      expect(await screen.findByText("/server.properties")).toBeInTheDocument()
      expect(
        screen.getByRole("button", { name: "Upload file" }),
      ).toBeInTheDocument()
      expect(
        screen.getByRole("button", { name: "Search files" }),
      ).toBeInTheDocument()
      expect(screen.queryByRole("tablist")).not.toBeInTheDocument()

      await userEvent.click(screen.getByRole("button", { name: "Upload file" }))
      const sheet = await screen.findByRole("dialog")
      await userEvent.type(within(sheet).getByLabelText("Path"), "/motd.txt")
      await userEvent.type(within(sheet).getByLabelText("Content"), "Welcome")
      await userEvent.click(
        within(sheet).getByRole("button", { name: "Upload" }),
      )
      await waitFor(() => {
        expect(signedBody).toEqual({ action: "upload", path: "/motd.txt" })
        expect(uploaded).toBe("Welcome")
      })
      expect(
        screen.queryByText("Relayed through the panel"),
      ).not.toBeInTheDocument()
    },
  )

  it(
    "downloads and deletes a file with confirmation",
    {
      timeout: 180_000,
    },
    async () => {
      let deleted = false
      panel.on(`GET /api/v1/servers/${server.id}/files`, () =>
        json(page([file])),
      )
      panel.on(`POST /api/v1/servers/${server.id}/files/signed-url`, () =>
        json({
          url: "https://node.example.com:7172/v1/files/fake-1/download?path=%2Fserver.properties&ticket=t1",
          expires_at: "2026-12-22T13:00:00Z",
        }),
      )
      panel.on(
        "GET /v1/files/fake-1/download",
        () =>
          new Response("motd=hi", {
            status: 200,
            headers: { "Content-Type": "text/plain" },
          }),
      )
      panel.on(`DELETE /api/v1/servers/${server.id}/files`, () => {
        deleted = true

        return new Response(null, { status: 204 })
      })
      openFiles(admin, { full_access: true, permissions: [] })

      expect(
        await screen.findByText("/server.properties", {}, SLOW),
      ).toBeInTheDocument()
      await userEvent.click(
        screen.getByRole("button", { name: "Actions for /server.properties" }),
      )
      await userEvent.click(screen.getByRole("menuitem", { name: "Download" }))
      expect(
        await screen.findByText("Downloaded /server.properties"),
      ).toBeInTheDocument()
      expect(screen.getByText("motd=hi")).toBeInTheDocument()
      expect(
        screen.queryByText("Relayed through the panel"),
      ).not.toBeInTheDocument()

      await userEvent.click(
        screen.getByRole("button", { name: "Actions for /server.properties" }),
      )
      await userEvent.click(screen.getByRole("menuitem", { name: "Delete" }))
      const dialog = await screen.findByRole("alertdialog")
      await userEvent.click(
        within(dialog).getByRole("button", { name: "Delete" }),
      )
      await waitFor(() => {
        expect(deleted).toBe(true)
      })
    },
  )

  it(
    "hides file mutations from a read-only subuser",
    {
      timeout: 180_000,
    },
    async () => {
      panel.on(`GET /api/v1/servers/${server.id}/files`, () =>
        json(page([file])),
      )
      openFiles(subuser, { full_access: false, permissions: ["file.read"] })

      expect(
        await screen.findByText("/server.properties", {}, SLOW),
      ).toBeInTheDocument()
      expect(screen.queryByRole("button", { name: "Upload file" })).toBeNull()
      expect(screen.queryByRole("button", { name: "Rename" })).toBeNull()
      expect(
        screen.queryByRole("button", { name: "Create directory" }),
      ).toBeNull()
      expect(screen.queryByRole("button", { name: "Compress" })).toBeNull()

      await userEvent.click(
        screen.getByRole("button", { name: "Actions for /server.properties" }),
      )
      expect(
        screen.getByRole("menuitem", { name: "Download" }),
      ).toBeInTheDocument()
      expect(screen.queryByRole("menuitem", { name: "Delete" })).toBeNull()
    },
  )

  it(
    "falls back to the panel relay when the direct download URL fails",
    {
      timeout: 180_000,
    },
    async () => {
      let relayed = false
      panel.on(`GET /api/v1/servers/${server.id}/files`, () =>
        json(page([file])),
      )
      panel.on(`POST /api/v1/servers/${server.id}/files/signed-url`, () =>
        json({
          url: "https://node.example.com:7172/v1/files/fake-1/download?path=%2Fserver.properties&ticket=t1",
          expires_at: "2026-12-22T13:00:00Z",
        }),
      )
      panel.on("GET /v1/files/fake-1/download", () =>
        problem(502, "the node data port is unreachable"),
      )
      panel.on(`GET /api/v1/servers/${server.id}/files/download`, () => {
        relayed = true

        return json({
          path: file.path,
          content: "relayed=hi",
          content_base64: "",
        })
      })
      openFiles(admin, { full_access: true, permissions: [] })

      expect(
        await screen.findByText("/server.properties", {}, SLOW),
      ).toBeInTheDocument()
      await userEvent.click(
        screen.getByRole("button", { name: "Actions for /server.properties" }),
      )
      await userEvent.click(screen.getByRole("menuitem", { name: "Download" }))
      expect(await screen.findByText("relayed=hi")).toBeInTheDocument()
      expect(relayed).toBe(true)
      expect(
        await screen.findByText("Relayed through the panel"),
      ).toBeInTheDocument()
    },
  )

  it(
    "falls back to the panel relay when the direct upload URL fails",
    {
      timeout: 180_000,
    },
    async () => {
      let uploaded: unknown
      panel.on(`GET /api/v1/servers/${server.id}/files`, () =>
        json(page([file])),
      )
      panel.on(`POST /api/v1/servers/${server.id}/files/signed-url`, () =>
        json({
          url: "https://node.example.com:7172/v1/files/fake-1/upload?path=%2Fmotd.txt&ticket=t1",
          expires_at: "2026-12-22T13:00:00Z",
        }),
      )
      panel.on("POST /v1/files/fake-1/upload", () =>
        problem(502, "the node data port is unreachable"),
      )
      panel.on(`POST /api/v1/servers/${server.id}/files`, async (request) => {
        uploaded = await request.json()

        return json(file, 201)
      })
      openFiles(admin, { full_access: true, permissions: [] })

      expect(
        await screen.findByText("/server.properties", {}, SLOW),
      ).toBeInTheDocument()
      await userEvent.click(screen.getByRole("button", { name: "Upload file" }))
      const sheet = await screen.findByRole("dialog")
      await userEvent.type(within(sheet).getByLabelText("Path"), "/motd.txt")
      await userEvent.type(within(sheet).getByLabelText("Content"), "Welcome")
      await userEvent.click(
        within(sheet).getByRole("button", { name: "Upload" }),
      )
      await waitFor(() => {
        expect(uploaded).toMatchObject({
          path: "/motd.txt",
          content: "Welcome",
          permissions: "0644",
        })
      })
      expect(
        await screen.findByText("Relayed through the panel"),
      ).toBeInTheDocument()
    },
  )

  it(
    "shows the error when the node refuses the file ticket",
    {
      timeout: 180_000,
    },
    async () => {
      panel.on(`GET /api/v1/servers/${server.id}/files`, () =>
        json(page([file])),
      )
      panel.on(`POST /api/v1/servers/${server.id}/files/signed-url`, () =>
        problem(503, "the node data endpoint refused the file ticket"),
      )
      openFiles(admin, { full_access: true, permissions: [] })

      expect(
        await screen.findByText("/server.properties", {}, SLOW),
      ).toBeInTheDocument()
      await userEvent.click(
        screen.getByRole("button", { name: "Actions for /server.properties" }),
      )
      await userEvent.click(screen.getByRole("menuitem", { name: "Download" }))
      await waitFor(() => {
        expect(
          panel.calls.some((request) =>
            request.url.includes("files/signed-url"),
          ),
        ).toBe(true)
      })
      expect(
        await screen.findByText(
          "the node data endpoint refused the file ticket",
        ),
      ).toBeInTheDocument()
      expect(
        panel.calls.some((request) =>
          request.url.includes(`/servers/${server.id}/files/download`),
        ),
      ).toBe(false)
    },
  )
})
