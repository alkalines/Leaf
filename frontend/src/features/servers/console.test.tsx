import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { installPanel, json } from "@/test/panel"
import { Console } from "./console"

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
}

/// The terminal is a canvas-backed widget that jsdom does not lay out, so the
/// component is exercised through the xterm instance it builds.
const written: string[] = []
const typed: ((input: string) => void)[] = []

vi.mock("@xterm/xterm", () => ({
  Terminal: class {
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

    dispose() {}
  },
}))

vi.mock("@xterm/addon-fit", () => ({
  FitAddon: class {
    fit() {}
  },
}))

beforeEach(() => {
  FakeSocket.instances = []
  written.length = 0
  typed.length = 0
  vi.stubGlobal("WebSocket", FakeSocket)
})

afterEach(() => {
  vi.unstubAllGlobals()
})

/// Stand-in for the noVNC RFB client, recording what the console attached.
const rfbAttachments: { url: string; password?: string }[] = []

vi.mock("@novnc/novnc", () => ({
  default: class {
    scaleViewport = false
    constructor(
      _target: HTMLElement,
      url: string,
      options?: { credentials?: { password?: string } },
    ) {
      rfbAttachments.push({ url, password: options?.credentials?.password })
    }
    focus() {}
    disconnect() {}
  },
}))

describe("the console", () => {
  it("writes what the panel sends and sends what is typed", async () => {
    render(<Console serverId="s1" kind="container" running />)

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

  it("attaches noVNC to the VNC websocket for a virtual machine", async () => {
    const panel = installPanel()
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({
        host: "127.0.0.1",
        port: 5900,
        password: "session-pw",
        keymap: "de-de",
      }),
    )
    rfbAttachments.length = 0

    render(<Console serverId="s1" kind="vm" running />)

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
    rfbAttachments.length = 0
    FakeSocket.instances.length = 0

    render(<Console serverId="s1" kind="vm" running />)

    await waitFor(() => {
      expect(rfbAttachments).toHaveLength(1)
    })
    expect(screen.getByRole("button", { name: "VNC" })).toHaveAttribute(
      "aria-pressed",
      "true",
    )

    await userEvent.click(screen.getByRole("button", { name: "Serial" }))

    await waitFor(() => {
      expect(FakeSocket.instances).toHaveLength(1)
    })
    expect(FakeSocket.instances[0].url).toContain("/api/v1/servers/s1/console")
    expect(screen.getByRole("button", { name: "Serial" })).toHaveAttribute(
      "aria-pressed",
      "true",
    )
  })

  it("shows the error when the VNC session cannot open", async () => {
    const panel = installPanel()
    panel.on("POST /api/v1/servers/s1/vnc/sessions", () =>
      json({ detail: "the virtual machine is not running", status: 409 }, 409),
    )

    render(<Console serverId="s1" kind="vm" running />)

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the virtual machine is not running",
    )
  })

  it("asks to start a stopped server", () => {
    render(<Console serverId="s1" kind="container" running={false} />)

    expect(screen.getByText(/Start the server/)).toBeInTheDocument()
    expect(FakeSocket.instances).toHaveLength(0)
  })
})
