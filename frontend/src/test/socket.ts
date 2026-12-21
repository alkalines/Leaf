/// A stand-in for the browser's WebSocket, so a stream runs without a network.
export class FakeSocket {
  static instances: FakeSocket[] = []
  static CONNECTING = 0
  static OPEN = 1
  static CLOSING = 2
  static CLOSED = 3

  onopen: ((event: unknown) => void) | null = null
  onmessage: ((event: { data: string | ArrayBuffer }) => void) | null = null
  onclose: ((event: { code: number }) => void) | null = null
  onerror: ((event: unknown) => void) | null = null
  readyState = 1
  binaryType = "blob"
  protocol = ""
  readonly sent: unknown[] = []
  readonly url: string
  private readonly listeners = new Map<string, Set<(event: unknown) => void>>()

  constructor(url: string) {
    this.url = url
    FakeSocket.instances.push(this)
  }

  static reset() {
    FakeSocket.instances = []
  }

  static find(fragment: string) {
    return FakeSocket.instances.find((socket) => socket.url.includes(fragment))
  }

  addEventListener(type: string, listener: (event: unknown) => void) {
    const listeners = this.listeners.get(type) ?? new Set()
    listeners.add(listener)
    this.listeners.set(type, listeners)
  }

  removeEventListener(type: string, listener: (event: unknown) => void) {
    this.listeners.get(type)?.delete(listener)
  }

  send(data: unknown) {
    this.sent.push(data)
  }

  close() {
    this.readyState = 3
  }

  /// Drive a successful connection.
  open() {
    this.readyState = 1
    this.dispatch("open", {})
  }

  /// Drive a frame from the server.
  emit(data: string) {
    this.dispatch("message", { data })
  }

  /// Drop the connection the way a network failure does.
  drop(code = 1006) {
    this.readyState = 3
    this.dispatch("close", { code })
  }

  private dispatch(type: string, event: unknown) {
    if (type === "open") {
      this.onopen?.(event)
    } else if (type === "message") {
      this.onmessage?.(event as { data: string | ArrayBuffer })
    } else if (type === "close") {
      this.onclose?.(event as { code: number })
    } else if (type === "error") {
      this.onerror?.(event)
    }
    for (const listener of this.listeners.get(type) ?? []) {
      listener(event)
    }
  }
}
