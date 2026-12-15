//! A WebSocket that reconnects, so a chart or a console survives a dropped link.

/// How the helper behaves, with the defaults a screen rarely overrides.
export type SocketOptions = {
  /// The absolute or same-origin URL, e.g. `ws://host/api/v1/servers/x/console`.
  url: string
  /// Called for every text or binary frame.
  onMessage: (data: string | ArrayBuffer) => void
  /// Called once per successful connection, which is where a screen resets state.
  onOpen?: () => void
  /// Called on every close, with the code the peer sent.
  onClose?: (code: number) => void
  /// The first reconnect delay, doubled on each failure.
  baseDelayMs?: number
  /// The cap on the reconnect delay.
  maxDelayMs?: number
}

/// A live socket that reconnects with exponential backoff until it is closed.
export type Socket = {
  /// Send one frame, if the socket is open.
  send: (data: string | Blob | BufferSource) => void
  /// Stop reconnecting and close, which the caller does on unmount.
  close: () => void
  /// Whether a connection is currently open.
  readonly isOpen: boolean
}

/// The `readyState` a socket reports once its handshake finished.
///
/// The numeric value rather than `WebSocket.OPEN`: the constant lives on the
/// constructor, and a test double does not have to mirror it.
const OPEN = 1

/// The WebSocket URL for a panel path, on the same origin the page came from.
export function socketUrl(path: string): string {
  const scheme = window.location.protocol === "https:" ? "wss:" : "ws:"

  return `${scheme}//${window.location.host}${path}`
}

/// Open a socket that reconnects until [`Socket.close`] is called.
///
/// A screen keeps one of these per stream: the reconnect policy lives here, so
/// no component carries its own retry loop.
export function connect(options: SocketOptions): Socket {
  const baseDelayMs = options.baseDelayMs ?? 500
  const maxDelayMs = options.maxDelayMs ?? 10_000

  let socket: WebSocket | null = null
  let delay = baseDelayMs
  let closed = false
  let timer: ReturnType<typeof setTimeout> | undefined

  const open = () => {
    if (closed) {
      return
    }

    socket = new WebSocket(options.url)
    socket.binaryType = "arraybuffer"

    socket.onopen = () => {
      // A successful connection resets the backoff, so a transient drop does
      // not leave the next reconnect slow.
      delay = baseDelayMs
      options.onOpen?.()
    }

    socket.onmessage = (event) => {
      options.onMessage(event.data)
    }

    socket.onclose = (event) => {
      options.onClose?.(event.code)

      if (closed) {
        return
      }

      timer = setTimeout(open, delay)
      delay = Math.min(delay * 2, maxDelayMs)
    }

    socket.onerror = () => {
      // An error is always followed by a close, which schedules the reconnect.
      socket?.close()
    }
  }

  open()

  return {
    send(data) {
      if (socket?.readyState === OPEN) {
        socket.send(data)
      }
    },
    close() {
      closed = true
      clearTimeout(timer)
      socket?.close()
    },
    get isOpen() {
      return socket?.readyState === OPEN
    },
  }
}
