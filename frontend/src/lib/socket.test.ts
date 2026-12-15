import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { connect, socketUrl } from "./socket"

/// A stand-in for the browser's WebSocket, so a test drives every event.
class FakeSocket {
  static instances: FakeSocket[] = []

  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: ((event: { code: number }) => void) | null = null
  onerror: (() => void) | null = null
  readyState = 0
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
    this.onclose?.({ code: 1000 })
  }

  /// Drive a successful connection.
  open() {
    this.readyState = 1
    this.onopen?.()
  }

  /// Drive a frame from the server.
  emit(data: string) {
    this.onmessage?.({ data })
  }
}

const latest = () => FakeSocket.instances[FakeSocket.instances.length - 1]

beforeEach(() => {
  FakeSocket.instances = []
  vi.stubGlobal("WebSocket", FakeSocket)
  vi.stubGlobal("window", {
    location: { protocol: "http:", host: "panel.test" },
  })
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe("socketUrl", () => {
  it("uses ws on an http page", () => {
    expect(socketUrl("/api/v1/servers/a/console")).toBe(
      "ws://panel.test/api/v1/servers/a/console",
    )
  })

  it("uses wss on an https page", () => {
    vi.stubGlobal("window", {
      location: { protocol: "https:", host: "panel.test" },
    })

    expect(socketUrl("/api/v1/x")).toBe("wss://panel.test/api/v1/x")
  })
})

describe("connect", () => {
  it("delivers every frame to the caller", () => {
    const frames: string[] = []
    connect({
      url: "ws://panel.test/x",
      onMessage: (data) => frames.push(String(data)),
    })

    latest().emit("one")
    latest().emit("two")

    expect(frames).toEqual(["one", "two"])
  })

  it("reconnects after a close, with a growing delay", () => {
    vi.useFakeTimers()
    connect({ url: "ws://panel.test/x", onMessage: () => {} })
    expect(FakeSocket.instances).toHaveLength(1)

    latest().close()
    vi.advanceTimersByTime(499)
    expect(FakeSocket.instances).toHaveLength(1)

    vi.advanceTimersByTime(1)
    expect(FakeSocket.instances).toHaveLength(2)
  })

  it("resets the delay after a successful connection", () => {
    vi.useFakeTimers()
    connect({ url: "ws://panel.test/x", onMessage: () => {} })

    latest().open()
    latest().close()
    vi.advanceTimersByTime(500)
    expect(FakeSocket.instances).toHaveLength(2)
  })

  it("stops reconnecting once closed by the caller", () => {
    vi.useFakeTimers()
    const socket = connect({ url: "ws://panel.test/x", onMessage: () => {} })

    socket.close()
    vi.advanceTimersByTime(60_000)

    expect(FakeSocket.instances).toHaveLength(1)
  })

  it("sends only while the socket is open", () => {
    const socket = connect({ url: "ws://panel.test/x", onMessage: () => {} })

    socket.send("dropped")
    expect(latest().sent).toEqual([])

    latest().open()
    socket.send("kept")

    expect(latest().sent).toEqual(["kept"])
    expect(socket.isOpen).toBe(true)
  })
})
