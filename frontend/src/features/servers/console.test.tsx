import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { installPanel, json, type Panel, problem } from "@/test/panel"
import { Console } from "./console"

const page = <T,>(items: T[]) => ({
  data: items,
  meta: { page: 1, per_page: 25, total: items.length },
})

/// A stand-in for the browser's WebSocket, so a test drives both directions.
class FakeSocket {
  static instances: FakeSocket[] = []

  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: ((event: { code: number }) => void) | null = null
  onerror: (() => void) | null = null
  readyState = 1
  binaryType = "blob"
  readonly sent: unknown[] = []
  readonly url: string

  constructor(url: string) {
    this.url = url
    FakeSocket.instances.push(this)
  }

  send(data: unknown) {
    this.sent.push(data)
  }

  close() {
    this.readyState = 3
  }

  /// Drive a frame from the panel.
  emit(data: string) {
    this.onmessage?.({ data })
  }

  /// Drop the connection the way a network failure does.
  drop(code = 1006) {
    this.readyState = 3
    this.onclose?.({ code })
  }
}

/// The terminal is a canvas-backed widget that jsdom does not lay out, so the
/// component is exercised through the xterm instance it builds.
const written: string[] = []
const typed: ((input: string) => void)[] = []
const terminals: { options: { rows?: number; fontSize?: number } }[] = []

vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    constructor(options: { rows?: number; fontSize?: number }) {
      if ("rows" in options && typeof options.rows !== "number") {
        throw new Error(`rows must be numeric, value: ${options.rows}`)
      }
      terminals.push({ options })
    }

    loadAddon() {}

    open() {}

    write(data: string | Uint8Array) {
      written.push(
        typeof data === "string" ? data : new TextDecoder().decode(data),
      )
    }

    onData(handler: (input: string) => void) {
      typed.push(handler)

      return { dispose: () => {} }
    }

    resize() {}

    clear() {}

    dispose() {}
  },
}))

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    fit() {}
  },
}))

/// Stand-in for the noVNC RFB client, recording what the console attached and
/// what controls the user triggered on it.
const rfbAttachments: { url: string; password?: string }[] = []
const rfbClients: FakeRfb[] = []
const rfbKeys: { keysym: number; code: string; down: boolean }[] = []
const rfbClipboards: string[] = []
let rfbCtrlAltDel = 0
let rfbDisconnects = 0

class FakeRfb {
  scaleViewport = false
  private readonly listeners = new Map<string, Set<() => void>>()

  constructor(
    _target: HTMLElement,
    url: string,
    options?: { credentials?: { password?: string } },
  ) {
    rfbAttachments.push({ url, password: options?.credentials?.password })
    rfbClients.push(this)
  }

  addEventListener(event: string, handler: () => void) {
    const handlers = this.listeners.get(event) ?? new Set()
    handlers.add(handler)
    this.listeners.set(event, handlers)
  }

  removeEventListener(event: string, handler: () => void) {
    this.listeners.get(event)?.delete(handler)
  }

  emit(event: string) {
    for (const handler of this.listeners.get(event) ?? []) {
      handler()
    }
  }

  focus() {}

  disconnect() {
    rfbDisconnects += 1
  }

  sendCtrlAltDel() {
    rfbCtrlAltDel += 1
  }

  sendKey(keysym: number, code: string, down: boolean) {
    rfbKeys.push({ keysym, code, down })
  }

  clipboardPasteFrom(text: string) {
    rfbClipboards.push(text)
  }
}

vi.mock("@novnc/novnc", () => ({ default: FakeRfb }))

let panel: Panel

const account = (customization?: Record<string, unknown>) => ({
  id: "6a1c1f1e-0000-4000-8000-000000000001",
  email: "owner@example.com",
  is_admin: false,
  two_factor_active: false,
  customization,
})

function renderConsole(
  props: Partial<{
    serverId: string
    name: string
    status: string
    kind: string
    running: boolean
  }> = {},
) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 0 } },
  })
  const tree = (next: typeof props) => {
    const running = next.running ?? true

    return (
      <QueryClientProvider client={queryClient}>
        <Console
          serverId="s1"
          name="test-server"
          status={running ? "running" : "stopped"}
          kind="container"
          running={running}
          {...next}
        />
      </QueryClientProvider>
    )
  }
  const view = render(tree(props))

  return {
    ...view,
    rerenderConsole: (next: typeof props = {}) =>
      view.rerender(tree({ ...props, ...next })),
  }
}

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/users/me", () => json(account()))
  panel.on("GET /api/v1/servers/s1/commands/history", () => json(page([])))
  panel.on("GET /api/v1/servers/s1/console", () =>
    problem(400, "expected a websocket upgrade"),
  )
  panel.on("GET /api/v1/servers/s1/vnc", () =>
    problem(400, "expected a websocket upgrade"),
  )
  FakeSocket.instances = []
  written.length = 0
  typed.length = 0
  terminals.length = 0
  rfbAttachments.length = 0
  rfbClients.length = 0
  rfbKeys.length = 0
  rfbClipboards.length = 0
  rfbCtrlAltDel = 0
  rfbDisconnects = 0
  vi.stubGlobal("WebSocket", FakeSocket)
})

afterEach(() => {
  vi.unstubAllGlobals()
  Reflect.deleteProperty(URL, "createObjectURL")
  Reflect.deleteProperty(URL, "revokeObjectURL")
  Reflect.deleteProperty(navigator, "clipboard")
  Reflect.deleteProperty(document, "fullscreenElement")
  Reflect.deleteProperty(document, "exitFullscreen")
  Reflect.deleteProperty(HTMLElement.prototype, "requestFullscreen")
})

describe("the console", () => {
  it("writes what the panel sends and sends what is typed", async () => {
    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    const socket = FakeSocket.instances[0]
    expect(socket.url).toContain("/api/v1/servers/s1/console")

    socket.emit("hello from the server")

    expect(written).toContain("hello from the server")

    typed[0]("ls\n")

    expect(socket.sent).toEqual(["ls\n"])
  })

  it("sends a resize frame when the terminal opens", async () => {
    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    FakeSocket.instances[0].onopen?.()

    expect(
      FakeSocket.instances[0].sent.some(
        (frame) =>
          typeof frame === "string" && frame.includes('"type":"resize"'),
      ),
    ).toBe(true)
  })

  it("stretches the terminal to fill the console area", async () => {
    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    expect(screen.getByTestId("console")).toHaveClass("min-h-64", "flex-1")
  })

  it("submits a command to the command endpoint and shows the console stream in the terminal", async () => {
    let body: unknown
    panel.on("POST /api/v1/servers/s1/commands", async (request) => {
      body = await request.json()

      return json({ output: "hello from the command\n" })
    })

    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    const input = screen.getByLabelText("Command")
    await userEvent.type(input, "echo hello{enter}")

    await waitFor(() => {
      expect(body).toEqual({ command: "echo hello" })
    })
    expect(input).toHaveValue("")
    FakeSocket.instances[0].emit("hello from the command\n")
    await waitFor(() => {
      expect(written.join("")).toContain("hello from the command\n")
    })
  })

  it("recalls previous commands from history with the arrow keys", async () => {
    panel.on("GET /api/v1/servers/s1/commands/history", () =>
      json(page(["uptime", "ls -la"])),
    )

    renderConsole()

    const input = screen.getByLabelText("Command")
    await userEvent.type(input, "{arrowup}")
    await waitFor(() => {
      expect(input).toHaveValue("ls -la")
    })

    await userEvent.type(input, "{arrowup}")
    await waitFor(() => {
      expect(input).toHaveValue("uptime")
    })

    await userEvent.type(input, "{arrowdown}")
    await waitFor(() => {
      expect(input).toHaveValue("ls -la")
    })
  })

  it("applies the user's console row and font preferences", async () => {
    panel.on("GET /api/v1/users/me", () =>
      json(account({ console_rows: 40, console_font_size: 16 })),
    )

    renderConsole()

    await waitFor(() => {
      expect(terminals).toHaveLength(1)
    })
    expect(terminals[0].options).toMatchObject({ rows: 40, fontSize: 16 })
  })

  it("copies the console output", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    })

    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    FakeSocket.instances[0].emit("hello from the server\n")
    await userEvent.click(
      screen.getByRole("button", { name: "Copy console output" }),
    )

    expect(writeText).toHaveBeenCalledWith("hello from the server\n")
  })

  it("downloads the console output", async () => {
    let content = ""
    vi.stubGlobal(
      "Blob",
      class {
        constructor(parts: string[]) {
          content = parts.join("")
        }
      },
    )
    const createObjectURL = vi.fn((_blob: Blob) => "blob:console")
    Object.defineProperty(URL, "createObjectURL", {
      value: createObjectURL,
      configurable: true,
    })
    Object.defineProperty(URL, "revokeObjectURL", {
      value: vi.fn(),
      configurable: true,
    })
    const captured: { anchor: HTMLAnchorElement | null } = { anchor: null }
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      captured.anchor = this
    })

    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    FakeSocket.instances[0].emit("hello from the server\n")
    await userEvent.click(
      screen.getByRole("button", { name: "Download console output" }),
    )

    expect(captured.anchor?.download).toBe("test-server-console.log")
    expect(captured.anchor?.href).toBe("blob:console")
    expect(createObjectURL).toHaveBeenCalledTimes(1)
    expect(content).toBe("hello from the server\n")
  })

  it("shows an error banner when the console websocket closes unexpectedly", async () => {
    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    FakeSocket.instances[0].drop()

    const alert = await screen.findByRole("alert")
    expect(alert).toHaveTextContent(/connection closed unexpectedly/i)
    expect(within(alert).getByRole("link")).toHaveAttribute(
      "href",
      "/settings/activity",
    )
  })

  it("surfaces the refusal when a command cannot be sent", async () => {
    panel.on("POST /api/v1/servers/s1/commands", () =>
      problem(502, "the server is not running"),
    )

    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    const input = screen.getByLabelText("Command")
    await userEvent.type(input, "uptime{enter}")

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the server is not running",
    )
  })

  it("attaches noVNC to the VNC websocket for a virtual machine", async () => {
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "de-de",
      }),
    )

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbAttachments).toHaveLength(1)
    })
    expect(rfbAttachments[0].url).toContain("/api/v1/servers/s1/vnc")
    expect(rfbAttachments[0].password).toBe("session-pw")
  })

  it("switches a virtual machine from VNC to the serial console", async () => {
    const panel = installPanel()
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "de-de",
      }),
    )
    panel.on("GET /api/v1/servers/s1/vnc", () =>
      problem(400, "expected a websocket upgrade"),
    )
    panel.on("GET /api/v1/servers/s1/console", () =>
      problem(400, "expected a websocket upgrade"),
    )
    rfbAttachments.length = 0
    FakeSocket.instances.length = 0

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbAttachments).toHaveLength(1)
    })
    expect(
      screen.getByRole("combobox", { name: "Console mode" }),
    ).toHaveTextContent("VNC")
    const vncGroup = screen.getByRole("group", {
      name: "VNC console actions",
    })
    expect(
      within(vncGroup).getByRole("button", { name: "Send clipboard" }),
    ).toHaveTextContent("Clipboard")
    expect(
      within(vncGroup).getByRole("button", { name: "Fullscreen" }),
    ).toHaveTextContent("Fullscreen")
    expect(
      within(vncGroup).getByRole("button", { name: "Reconnect VNC" }),
    ).toHaveTextContent("Reconnect")
    expect(
      within(vncGroup).getByRole("button", { name: "Shortcuts" }),
    ).toHaveTextContent("Shortcuts")

    await userEvent.click(
      screen.getByRole("combobox", { name: "Console mode" }),
    )
    await userEvent.click(await screen.findByRole("option", { name: "Serial" }))

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    expect(FakeSocket.instances[0].url).toContain("/api/v1/servers/s1/console")
    expect(
      screen.getByRole("combobox", { name: "Console mode" }),
    ).toHaveTextContent("Serial")
    const serialGroup = screen.getByRole("group", {
      name: "Serial console actions",
    })
    expect(
      within(serialGroup).getByRole("button", { name: "Copy console output" }),
    ).toHaveTextContent("Copy")
    expect(
      within(serialGroup).getByRole("button", {
        name: "Download console output",
      }),
    ).toHaveTextContent("Download")
  })

  it("shows the error when the VNC session cannot open", async () => {
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({ detail: "the virtual machine is not running", status: 409 }, 409),
    )

    renderConsole({ kind: "vm" })

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the virtual machine is not running",
    )
  })

  it("sends keyboard shortcuts to a virtual machine over VNC", async () => {
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "en-us",
      }),
    )

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbClients).toHaveLength(1)
    })
    await userEvent.click(screen.getByRole("button", { name: "Shortcuts" }))
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Ctrl+Alt+Del" }),
    )
    expect(rfbCtrlAltDel).toBe(1)

    await userEvent.click(screen.getByRole("button", { name: "Shortcuts" }))
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Alt+Tab" }),
    )
    expect(rfbKeys.map((key) => `${key.code}:${key.down}`)).toEqual([
      "AltLeft:true",
      "Tab:true",
      "Tab:false",
      "AltLeft:false",
    ])
  })

  it("sends the browser clipboard to a virtual machine over VNC", async () => {
    const readText = vi.fn().mockResolvedValue("echo hello")
    Object.defineProperty(navigator, "clipboard", {
      value: { readText },
      configurable: true,
    })
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "en-us",
      }),
    )

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbClients).toHaveLength(1)
    })
    await userEvent.click(
      screen.getByRole("button", { name: "Send clipboard" }),
    )
    await waitFor(() => {
      expect(rfbClipboards).toEqual(["echo hello"])
    })
  })

  it("toggles fullscreen for a virtual machine console", async () => {
    let fullscreen: Element | null = null
    Object.defineProperty(document, "fullscreenElement", {
      get: () => fullscreen,
      configurable: true,
    })
    const requestFullscreen = vi.fn(() => {
      fullscreen = screen.getByTestId("vnc-console")

      return Promise.resolve()
    })
    const exitFullscreen = vi.fn(() => {
      fullscreen = null

      return Promise.resolve()
    })
    Object.defineProperty(HTMLElement.prototype, "requestFullscreen", {
      value: requestFullscreen,
      configurable: true,
    })
    Object.defineProperty(document, "exitFullscreen", {
      value: exitFullscreen,
      configurable: true,
    })
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "en-us",
      }),
    )

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbClients).toHaveLength(1)
    })
    await userEvent.click(screen.getByRole("button", { name: "Fullscreen" }))
    expect(requestFullscreen).toHaveBeenCalled()

    await userEvent.click(screen.getByRole("button", { name: "Fullscreen" }))
    expect(exitFullscreen).toHaveBeenCalled()
  })

  it("retries a dropped virtual machine VNC session automatically", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      let sessions = 0
      panel.on("POST /api/v1/servers/s1/vnc/sessions", () => {
        sessions += 1

        return json({
          host: "127.0.0.1",
          port: 5900,
          password: `session-pw-${sessions}`,
          keymap: "en-us",
        })
      })

      renderConsole({ kind: "vm" })

      await waitFor(() => {
        expect(rfbAttachments).toHaveLength(1)
      })
      act(() => {
        rfbClients[0].emit("connect")
      })
      expect(
        screen.queryByRole("button", { name: "Reconnect VNC" }),
      ).not.toBeInTheDocument()
      act(() => {
        rfbClients[0].emit("disconnect")
      })

      const alert = await screen.findByRole("alert")
      expect(alert).toHaveTextContent(/Reconnecting \(1\/10\)/)
      expect(
        screen.getByRole("button", { name: "Reconnect VNC" }),
      ).toBeDisabled()
      expect(
        within(alert).getByRole("button", { name: "Reconnect" }),
      ).toBeDisabled()

      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000)
      })

      await waitFor(() => {
        expect(rfbAttachments).toHaveLength(2)
      })
      expect(rfbAttachments[1].password).toBe("session-pw-2")
      expect(rfbDisconnects).toBe(1)
      act(() => {
        rfbClients[1].emit("connect")
      })
      await waitFor(() => {
        expect(
          screen.queryByRole("button", { name: "Reconnect VNC" }),
        ).not.toBeInTheDocument()
      })
      expect(screen.queryByRole("alert")).not.toBeInTheDocument()
    } finally {
      vi.useRealTimers()
    }
  })

  it("stops auto retrying after ten attempts and re-enables both reconnect buttons", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      let sessions = 0
      panel.on("POST /api/v1/servers/s1/vnc/sessions", () => {
        sessions += 1

        return problem(409, "the virtual machine is not running")
      })

      renderConsole({ kind: "vm" })

      const alert = await screen.findByRole("alert")
      expect(alert).toHaveTextContent(/Reconnecting \(1\/10\)/)

      for (let attempt = 1; attempt <= 10; attempt += 1) {
        await act(async () => {
          await vi.advanceTimersByTimeAsync(3000)
        })
        await waitFor(() => {
          expect(sessions).toBe(attempt + 1)
        })
      }

      const finalAlert = await screen.findByRole("alert")
      expect(finalAlert).toHaveTextContent("the virtual machine is not running")
      expect(finalAlert).not.toHaveTextContent("Reconnecting")
      expect(
        screen.getByRole("button", { name: "Reconnect VNC" }),
      ).toBeEnabled()
      const reconnect = within(finalAlert).getByRole("button", {
        name: "Reconnect",
      })
      expect(reconnect).toBeEnabled()

      fireEvent.click(reconnect)
      await waitFor(() => {
        expect(sessions).toBe(12)
      })
      expect(await screen.findByRole("alert")).toHaveTextContent(
        /Reconnecting \(1\/10\)/,
      )
    } finally {
      vi.useRealTimers()
    }
  })

  it("asks to start a stopped server", () => {
    renderConsole({ running: false })

    expect(screen.getByText(/Start the server/)).toBeInTheDocument()
    expect(FakeSocket.instances).toHaveLength(0)
  })

  it("keeps the terminal output when the server stops", async () => {
    const view = renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    FakeSocket.instances[0].emit("last line from the server\n")
    await waitFor(() => {
      expect(written.join("")).toContain("last line from the server\n")
    })

    view.rerenderConsole({ running: false })

    expect(screen.getByTestId("console")).toBeInTheDocument()
    expect(screen.queryByText(/Start the server/)).not.toBeInTheDocument()
    expect(written.join("")).toContain("last line from the server\n")
    expect(screen.queryByLabelText("Command")).not.toBeInTheDocument()
  })

  it("connects the terminal to the node data URL with a ticket", async () => {
    panel.on("GET /api/v1/servers/s1/console", () =>
      json({
        url: "wss://node.example.com:7172/v1/console/fake-container?ticket=t1",
        ticket: "t1",
        expires_at_unix_ms: 1_800_000_000_000,
      }),
    )

    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    expect(FakeSocket.instances[0].url).toBe(
      "wss://node.example.com:7172/v1/console/fake-container?ticket=t1",
    )
    expect(
      screen.queryByText("Relayed through the panel"),
    ).not.toBeInTheDocument()
    FakeSocket.instances[0].onopen?.()
    typed[0]("ls\n")
    expect(FakeSocket.instances[0].sent).toContain("ls\n")
  })

  it("falls back to the panel relay when the node data URL fails", async () => {
    panel.on("GET /api/v1/servers/s1/console", () =>
      json({
        url: "wss://node.example.com:7172/v1/console/fake-container?ticket=t1",
        ticket: "t1",
        expires_at_unix_ms: 1_800_000_000_000,
      }),
    )

    renderConsole()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    expect(FakeSocket.instances[0].url).toContain("node.example.com")
    FakeSocket.instances[0].drop()

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(2)
    })
    expect(FakeSocket.instances[1].url).toContain("/api/v1/servers/s1/console")
    expect(
      await screen.findByText("Relayed through the panel"),
    ).toBeInTheDocument()
  })

  it("shows the error when the node refuses the console ticket", async () => {
    panel.on("GET /api/v1/servers/s1/console", () =>
      problem(503, "the node data endpoint refused the console ticket"),
    )

    renderConsole()

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the node data endpoint refused the console ticket",
    )
    expect(FakeSocket.instances).toHaveLength(0)
  })

  it("attaches noVNC to the node data URL with a ticket for a virtual machine", async () => {
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "de-de",
      }),
    )
    panel.on("GET /api/v1/servers/s1/vnc", () =>
      json({
        url: "wss://node.example.com:7172/v1/vnc/vm-1?ticket=vnc-1",
        ticket: "vnc-1",
        expires_at_unix_ms: 1_800_000_000_000,
      }),
    )

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbAttachments).toHaveLength(1)
    })
    expect(rfbAttachments[0].url).toBe(
      "wss://node.example.com:7172/v1/vnc/vm-1?ticket=vnc-1&keymap=de-de",
    )
    expect(rfbAttachments[0].password).toBe("session-pw")
  })

  it("falls back to the panel VNC relay when the node data URL fails", async () => {
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "en-us",
      }),
    )
    panel.on("GET /api/v1/servers/s1/vnc", () =>
      json({
        url: "wss://node.example.com:7172/v1/vnc/vm-1?ticket=vnc-1",
        ticket: "vnc-1",
        expires_at_unix_ms: 1_800_000_000_000,
      }),
    )

    renderConsole({ kind: "vm" })

    await waitFor(() => {
      expect(rfbAttachments).toHaveLength(1)
    })
    expect(rfbAttachments[0].url).toContain("node.example.com")
    act(() => {
      rfbClients[0].emit("disconnect")
    })

    await waitFor(() => {
      expect(rfbAttachments).toHaveLength(2)
    })
    expect(rfbAttachments[1].url).toContain("/api/v1/servers/s1/vnc")
    expect(
      await screen.findByText("Relayed through the panel"),
    ).toBeInTheDocument()
  })
})
