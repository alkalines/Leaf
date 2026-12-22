import { FitAddon } from "@xterm/addon-fit"
import { Terminal } from "@xterm/xterm"
import type RFB from "@novnc/novnc"
import {
  ClipboardPaste,
  Copy,
  Download,
  Keyboard,
  Maximize,
  RefreshCw,
} from "lucide-react"
import {
  type FormEvent,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from "react"
import { toast } from "sonner"
import "@xterm/xterm/css/xterm.css"
import {
  listServerCommandHistory,
  openServerVncSession,
  sendServerCommand,
} from "@/client"
import { ErrorText } from "@/components/interface/primitives"
import { StatusBadge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { ButtonGroup } from "@/components/ui/button-group"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { connect, socketUrl } from "@/lib/socket"
import { consolePreferences } from "./console-preferences"

type VncShortcut = {
  label: string
  ctrlAltDel?: boolean
  keys?: { keysym: number; code: string }[]
}

const VNC_SHORTCUTS: VncShortcut[] = [
  { label: "Ctrl+Alt+Del", ctrlAltDel: true },
  {
    label: "Ctrl+Alt+Backspace",
    keys: [
      { keysym: 0xffe3, code: "ControlLeft" },
      { keysym: 0xffe9, code: "AltLeft" },
      { keysym: 0xff08, code: "Backspace" },
    ],
  },
  {
    label: "Alt+Tab",
    keys: [
      { keysym: 0xffe9, code: "AltLeft" },
      { keysym: 0xff09, code: "Tab" },
    ],
  },
  {
    label: "Ctrl+Shift+Esc",
    keys: [
      { keysym: 0xffe3, code: "ControlLeft" },
      { keysym: 0xffe1, code: "ShiftLeft" },
      { keysym: 0xff1b, code: "Escape" },
    ],
  },
]

const VNC_RETRY_LIMIT = 10
const VNC_RETRY_INTERVAL_MS = 3000

const DIRECT_CONNECT_TIMEOUT_MS = 3000

type ConsoleTicket = {
  url: string
  ticket: string
  expires_at_unix_ms: number
}

type ConsoleSocket = {
  send: (data: string) => void
  close: () => void
}

/// Ask the panel's console route for a node data-port ticket. A `400` means
/// the node's relay policy does not offer a direct URL, so the caller relays.
async function requestConsoleTicket(
  path: string,
): Promise<ConsoleTicket | null> {
  const response = await fetch(path, {
    credentials: "same-origin",
    headers: { Accept: "application/json" },
  })
  const contentType = response.headers.get("content-type") ?? ""
  if (response.status === 400) {
    return null
  }
  if (!response.ok) {
    const detail = await response
      .json()
      .then((body: { detail?: string }) => body.detail)
      .catch(() => undefined)
    throw new Error(
      detail ?? `The console route refused the request (${response.status}).`,
    )
  }
  if (!contentType.includes("application/json")) {
    return null
  }

  return (await response.json()) as ConsoleTicket
}

/// Open one direct data-port socket. It fails over to the panel relay on an
/// immediate error or a short connect timeout, and never retries the node URL.
function openDirectSocket(
  url: string,
  handlers: {
    onMessage: (data: string | ArrayBuffer) => void
    onOpen: () => void
    onFail: () => void
    onClose: () => void
  },
): ConsoleSocket {
  let settled = false
  let opened = false
  let closedByUs = false
  let socket: WebSocket | null = null
  let timer: ReturnType<typeof setTimeout> | undefined

  const fail = () => {
    if (settled) {
      return
    }
    settled = true
    clearTimeout(timer)
    socket?.close()
    handlers.onFail()
  }

  try {
    socket = new WebSocket(url)
  } catch {
    settled = true
    handlers.onFail()

    return { send: () => {}, close: () => {} }
  }

  timer = setTimeout(fail, DIRECT_CONNECT_TIMEOUT_MS)
  socket.binaryType = "arraybuffer"
  socket.onopen = () => {
    if (settled) {
      return
    }
    settled = true
    opened = true
    clearTimeout(timer)
    handlers.onOpen()
  }
  socket.onmessage = (event) => handlers.onMessage(event.data)
  socket.onerror = () => {
    if (!opened) {
      fail()
    }
  }
  socket.onclose = () => {
    if (!opened) {
      fail()

      return
    }
    if (!closedByUs) {
      handlers.onClose()
    }
  }

  return {
    send(data) {
      if (socket?.readyState === 1) {
        socket.send(data)
      }
    },
    close() {
      closedByUs = true
      clearTimeout(timer)
      socket?.close()
    },
  }
}

function withKeymap(url: string, keymap: string): string {
  if (keymap.trim() === "") {
    return url
  }
  const separator = url.includes("?") ? "&" : "?"

  return `${url}${separator}keymap=${encodeURIComponent(keymap)}`
}

/// The browser console attached to a server.
///
/// A container or a game server gets the xterm console over the panel's
/// websocket, plus a command input that submits through the panel's command
/// endpoint and recalls the server's recent commands with the arrow keys. A VM
/// defaults to the noVNC client attached to the panel's VNC websocket proxy and
/// offers a header switch to the serial console, which uses the same xterm path
/// as the other kinds. The socket is the panel's, and the panel relays it to
/// the agent, so the browser never reaches a node.
export function Console({
  serverId,
  name,
  status,
  kind,
  running,
}: {
  serverId: string
  name: string
  status: string
  kind: string
  running: boolean
}) {
  const host = useRef<HTMLDivElement | null>(null)
  const terminal = useRef<Terminal | null>(null)
  const output = useRef("")
  const sendResize = useRef<() => void>(() => {})
  const [vncError, setVncError] = useState<string | null>(null)
  const [vncConnected, setVncConnected] = useState(false)
  const [vncRetrying, setVncRetrying] = useState(false)
  const rfb = useRef<RFB | null>(null)
  const vncRetryCount = useRef(0)
  const [vncAttempt, setVncAttempt] = useState(0)
  const [socketError, setSocketError] = useState<string | null>(null)
  const [relayed, setRelayed] = useState(false)
  const [hasOutput, setHasOutput] = useState(false)
  const [command, setCommand] = useState("")
  const [commandError, setCommandError] = useState<string | null>(null)
  const [sending, setSending] = useState(false)
  const history = useRef<string[]>([])
  const historyIndex = useRef<number | null>(null)
  const historyLoad = useRef<Promise<void> | null>(null)
  const historyServer = useRef(serverId)
  const session = useSession()
  const { rows, fontSize } = consolePreferences(session.data?.customization)
  const [mode, setMode] = useState<"vnc" | "serial">("vnc")
  const usesVnc = kind === "vm" && mode === "vnc"
  const usesTerminal = kind !== "vm" || mode === "serial"
  const wasRunning = useRef(running)

  useEffect(() => {
    if (!usesTerminal || !host.current || session.isPending) {
      return
    }

    const container = host.current
    const term = new Terminal({
      convertEol: true,
      fontSize,
      theme: { background: "#0b0b0b" },
      ...(rows === undefined ? {} : { rows }),
    })
    const fit = new FitAddon()
    term.loadAddon(fit)
    term.open(container)
    fit.fit()
    if (rows !== undefined) {
      term.resize(term.cols, rows)
    }
    terminal.current = term

    const resize = () => {
      fit.fit()
      if (rows !== undefined) {
        term.resize(term.cols, rows)
      }
      sendResize.current()
    }
    window.addEventListener("resize", resize)
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(resize)
    observer?.observe(container)

    return () => {
      observer?.disconnect()
      window.removeEventListener("resize", resize)
      term.dispose()
      terminal.current = null
    }
  }, [serverId, usesTerminal, session.isPending, rows, fontSize])

  useEffect(() => {
    if (!usesTerminal || !running || session.isPending) {
      return
    }
    const term = terminal.current
    if (!term) {
      return
    }

    let disposed = false
    let socket: ConsoleSocket | null = null
    setSocketError(null)
    setRelayed(false)

    const onMessage = (data: string | ArrayBuffer) => {
      if (data instanceof ArrayBuffer) {
        const bytes = new Uint8Array(data)
        term.write(bytes)
        output.current += new TextDecoder().decode(bytes)
        setHasOutput(true)
        return
      }

      term.write(data)
      output.current += data
      setHasOutput(true)
    }
    const onOpen = () => {
      if (!disposed) {
        setSocketError(null)
      }
      sendResize.current()
    }
    const onClose = () => {
      if (!disposed) {
        setSocketError(
          "The console connection closed unexpectedly. Check the server state and the node connection, then try again.",
        )
      }
    }
    const relay = () => {
      if (disposed) {
        return
      }
      socket = connect({
        url: socketUrl(`/api/v1/servers/${serverId}/console`),
        onMessage,
        onOpen,
        onClose,
      })
      setRelayed(true)
    }

    const start = async () => {
      try {
        const ticket = await requestConsoleTicket(
          `/api/v1/servers/${serverId}/console`,
        )
        if (disposed) {
          return
        }
        if (ticket === null) {
          relay()

          return
        }
        socket = openDirectSocket(ticket.url, {
          onMessage,
          onOpen,
          onFail: () => {
            if (!disposed) {
              relay()
            }
          },
          onClose,
        })
      } catch (error) {
        if (!disposed) {
          setSocketError(
            error instanceof Error
              ? error.message
              : "The console ticket was refused.",
          )
        }
      }
    }
    void start()

    sendResize.current = () => {
      socket?.send(
        JSON.stringify({
          type: "resize",
          columns: term.cols,
          rows: term.rows,
        }),
      )
    }

    const typed = term.onData((input) => {
      socket?.send(input)
    })

    return () => {
      disposed = true
      sendResize.current = () => {}
      typed.dispose()
      socket?.close()
    }
  }, [serverId, usesTerminal, running, session.isPending, rows, fontSize])

  // A different server or a restart starts with an empty command line and
  // history, so a command from one server never leaks into another.
  useEffect(() => {
    output.current = ""
    setHasOutput(false)
    setSocketError(null)
    setRelayed(false)
    setCommand("")
    setCommandError(null)
    historyServer.current = serverId
    history.current = []
    historyIndex.current = null
    historyLoad.current = null
  }, [serverId, kind])

  // Starting a stopped server reconnects the console with fresh output, while
  // stopping keeps the last output visible in the terminal.
  useEffect(() => {
    if (running && !wasRunning.current) {
      output.current = ""
      setHasOutput(false)
      terminal.current?.clear()
      setCommand("")
      setCommandError(null)
    }
    wasRunning.current = running
  }, [running])

  // A different server, a restart, or a mode switch starts a fresh VNC
  // retry budget; automatic retries only change the attempt counter.
  useEffect(() => {
    vncRetryCount.current = 0
    setVncConnected(false)
    setVncRetrying(false)
    setVncError(null)
  }, [serverId, running, mode])

  // A VM's console is the noVNC client. The session call returns the password
  // the node expects; the panel route hands out the node's data URL with a
  // ticket when direct access is allowed, otherwise it relays the websocket.
  useEffect(() => {
    if (!usesVnc || !running || !host.current) {
      return
    }

    let disposed = false
    let detach = () => {}
    let retryTimer: ReturnType<typeof setTimeout> | undefined

    const fail = (message: string) => {
      if (disposed) {
        return
      }
      setVncConnected(false)
      if (vncRetryCount.current >= VNC_RETRY_LIMIT) {
        setVncRetrying(false)
        setVncError(message)

        return
      }
      vncRetryCount.current += 1
      setVncRetrying(true)
      setVncError(
        `${message} Reconnecting (${vncRetryCount.current}/${VNC_RETRY_LIMIT})…`,
      )
      retryTimer = setTimeout(() => {
        retryTimer = undefined
        if (!disposed) {
          setVncError(null)
          setVncAttempt((attempt) => attempt + 1)
        }
      }, VNC_RETRY_INTERVAL_MS)
    }

    const attach = async () => {
      try {
        const [{ default: RFB }, { data }] = await Promise.all([
          import("@novnc/novnc"),
          openServerVncSession({
            path: { id: serverId },
            throwOnError: true,
          }),
        ])
        if (disposed || !host.current || !data) {
          return
        }
        const ticket = await requestConsoleTicket(
          `/api/v1/servers/${serverId}/vnc`,
        )
        if (disposed || !host.current) {
          return
        }

        const mount = (url: string, viaRelay: boolean) => {
          if (disposed || !host.current) {
            return
          }
          setRelayed(viaRelay)
          const client = new RFB(host.current, url, {
            credentials: { password: data.password },
          })
          rfb.current = client
          let connectedOnce = false
          const connected = () => {
            connectedOnce = true
            if (!disposed) {
              vncRetryCount.current = 0
              setVncConnected(true)
              setVncRetrying(false)
              setVncError(null)
            }
          }
          const fallbackOrFail = (message: string) => {
            if (!connectedOnce && !viaRelay) {
              detach()
              mount(socketUrl(`/api/v1/servers/${serverId}/vnc`), true)

              return
            }
            fail(message)
          }
          const disconnected = () => {
            fallbackOrFail(
              "The VNC session closed. Restart the virtual machine or try again.",
            )
          }
          const securityFailure = () => {
            fallbackOrFail("The VNC session failed authentication.")
          }
          client.addEventListener("connect", connected)
          client.addEventListener("disconnect", disconnected)
          client.addEventListener("securityfailure", securityFailure)
          client.scaleViewport = true
          client.focus()
          detach = () => {
            client.removeEventListener("connect", connected)
            client.removeEventListener("disconnect", disconnected)
            client.removeEventListener("securityfailure", securityFailure)
            client.disconnect()
          }
        }

        if (ticket) {
          mount(withKeymap(ticket.url, data.keymap), false)
        } else {
          mount(socketUrl(`/api/v1/servers/${serverId}/vnc`), true)
        }
      } catch (error) {
        fail(toApiError(error).message)
      }
    }

    void attach()

    return () => {
      disposed = true
      clearTimeout(retryTimer)
      rfb.current = null
      detach()
    }
  }, [serverId, usesVnc, running, vncAttempt])

  async function loadHistory(): Promise<void> {
    const id = serverId
    if (historyLoad.current === null) {
      historyLoad.current = listServerCommandHistory({
        path: { id },
        throwOnError: true,
      })
        .then(({ data }) => {
          if (historyServer.current !== id) {
            return
          }

          const loaded = data?.data ?? []
          history.current = [
            ...loaded,
            ...history.current.filter((item) => !loaded.includes(item)),
          ]
        })
        .catch(() => {})
    }

    await historyLoad.current
  }

  async function handleHistoryKey(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") {
      return
    }

    event.preventDefault()
    await loadHistory()
    const items = history.current
    if (items.length === 0) {
      return
    }

    const current = historyIndex.current
    if (event.key === "ArrowUp") {
      const next =
        current === null ? items.length - 1 : Math.max(0, current - 1)
      historyIndex.current = next
      setCommand(items[next])
      return
    }

    if (current === null) {
      return
    }

    const next = current + 1
    if (next >= items.length) {
      historyIndex.current = null
      setCommand("")
      return
    }

    historyIndex.current = next
    setCommand(items[next])
  }

  async function submitCommand(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const line = command.trim()
    if (line.length === 0 || sending) {
      return
    }

    setSending(true)
    setCommandError(null)
    try {
      await sendServerCommand({
        path: { id: serverId },
        body: { command: line },
        throwOnError: true,
      })
      history.current = [...history.current, line]
      historyIndex.current = null
      setCommand("")
    } catch (error) {
      setCommandError(toApiError(error).message)
    } finally {
      setSending(false)
    }
  }

  async function copyOutput() {
    try {
      await navigator.clipboard.writeText(output.current)
      toast.success("Console output copied.")
    } catch {
      toast.error("Could not copy the console output.")
    }
  }

  function downloadOutput() {
    const blob = new Blob([output.current], { type: "text/plain" })
    const url = URL.createObjectURL(blob)
    const anchor = document.createElement("a")
    anchor.href = url
    anchor.download = `${name.replace(/[^a-z0-9._-]+/gi, "-")}-console.log`
    anchor.click()
    URL.revokeObjectURL(url)
  }

  function reconnectVnc() {
    vncRetryCount.current = 0
    setVncRetrying(false)
    setVncError(null)
    setVncAttempt((attempt) => attempt + 1)
  }

  async function sendClipboard() {
    const client = rfb.current
    if (!client) {
      return
    }
    if (!navigator.clipboard?.readText) {
      toast.error("Clipboard access is not available.")

      return
    }
    try {
      const text = await navigator.clipboard.readText()
      if (text.length > 0) {
        client.clipboardPasteFrom(text)
      }
    } catch {
      toast.error("Could not read the clipboard.")
    }
  }

  function toggleFullscreen() {
    const container = host.current
    if (!container) {
      return
    }
    if (document.fullscreenElement) {
      void document.exitFullscreen?.()

      return
    }
    void container.requestFullscreen?.()
  }

  function sendShortcut(shortcut: VncShortcut) {
    const client = rfb.current
    if (!client) {
      return
    }
    if (shortcut.ctrlAltDel) {
      client.sendCtrlAltDel()

      return
    }
    for (const key of shortcut.keys ?? []) {
      client.sendKey(key.keysym, key.code, true)
    }
    for (const key of [...(shortcut.keys ?? [])].reverse()) {
      client.sendKey(key.keysym, key.code, false)
    }
  }

  const vncControls = (
    <ButtonGroup aria-label="VNC console actions">
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button type="button" variant="outline" size="sm">
            <Keyboard />
            Shortcuts
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {VNC_SHORTCUTS.map((shortcut) => (
            <DropdownMenuItem
              key={shortcut.label}
              onSelect={() => sendShortcut(shortcut)}
            >
              {shortcut.label}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-label="Send clipboard"
        onClick={() => void sendClipboard()}
      >
        <ClipboardPaste />
        Clipboard
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-label="Fullscreen"
        onClick={toggleFullscreen}
      >
        <Maximize />
        Fullscreen
      </Button>
      {!vncConnected ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label="Reconnect VNC"
          disabled={vncRetrying}
          onClick={reconnectVnc}
        >
          <RefreshCw />
          Reconnect
        </Button>
      ) : null}
    </ButtonGroup>
  )

  const headerActions = (
    <ButtonGroup aria-label="Serial console actions">
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-label="Copy console output"
        onClick={() => void copyOutput()}
      >
        <Copy />
        Copy
      </Button>
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-label="Download console output"
        onClick={downloadOutput}
      >
        <Download />
        Download
      </Button>
    </ButtonGroup>
  )

  if (kind === "vm") {
    return (
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-md border bg-background">
        <ConsoleHeader
          name={name}
          status={status}
          relayed={relayed}
          center={
            <Select
              value={mode}
              onValueChange={(value) => {
                if (value === "vnc" || value === "serial") {
                  setMode(value)
                }
              }}
            >
              <SelectTrigger
                size="sm"
                aria-label="Console mode"
                className="w-28"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="vnc">VNC</SelectItem>
                <SelectItem value="serial">Serial</SelectItem>
              </SelectContent>
            </Select>
          }
        >
          {mode === "serial" ? headerActions : vncControls}
        </ConsoleHeader>
        {mode === "vnc" ? (
          !running ? (
            <ConsolePlaceholder>
              Start the server to attach a console.
            </ConsolePlaceholder>
          ) : vncError ? (
            <ConsolePlaceholder destructive>
              <div className="flex flex-col items-center gap-3">
                <span>{vncError}</span>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={vncRetrying}
                  onClick={reconnectVnc}
                >
                  Reconnect
                </Button>
              </div>
            </ConsolePlaceholder>
          ) : (
            <div
              ref={host}
              data-testid="vnc-console"
              className="min-h-64 flex-1 contain-size overflow-hidden bg-black"
            />
          )
        ) : (
          <div className="relative flex min-h-64 flex-1 flex-col overflow-hidden">
            <div
              ref={host}
              data-testid="console"
              className="min-h-64 flex-1 contain-size overflow-hidden bg-black p-1"
            />
            {!running && !hasOutput ? (
              <div className="absolute inset-0 flex items-center justify-center bg-background text-sm text-muted-foreground">
                Start the server to attach a console.
              </div>
            ) : null}
          </div>
        )}
      </div>
    )
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-md border bg-background">
      <ConsoleHeader name={name} status={status} relayed={relayed}>
        {headerActions}
      </ConsoleHeader>
      {running && socketError ? (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-2 border-b border-destructive/40 bg-card px-3 py-2 text-sm text-destructive"
        >
          <span>{socketError}</span>
          <a href="/settings/activity" className="underline">
            Troubleshooting
          </a>
        </div>
      ) : null}
      <div className="relative flex min-h-64 flex-1 flex-col overflow-hidden">
        <div
          ref={host}
          data-testid="console"
          className="min-h-64 flex-1 contain-size overflow-hidden bg-black p-1"
        />
        {!running && !hasOutput ? (
          <div className="absolute inset-0 flex items-center justify-center bg-background text-sm text-muted-foreground">
            Start the server to attach a console.
          </div>
        ) : null}
      </div>
      {running ? (
        <form
          onSubmit={submitCommand}
          className="flex items-center gap-2 border-t bg-background px-3 py-1.5"
        >
          <span aria-hidden className="font-mono text-sm text-muted-foreground">
            &gt;
          </span>
          <Input
            aria-label="Command"
            placeholder="Send a command to the console"
            value={command}
            disabled={sending}
            className="h-7 border-0 bg-transparent px-0 focus-visible:ring-0"
            onChange={(event) => {
              setCommand(event.target.value)
              historyIndex.current = null
            }}
            onKeyDown={handleHistoryKey}
          />
          <Button
            type="submit"
            size="sm"
            disabled={sending || command.trim().length === 0}
          >
            Send
          </Button>
        </form>
      ) : null}
      {commandError ? (
        <ErrorText className="border-t px-3 py-1.5">{commandError}</ErrorText>
      ) : null}
    </div>
  )
}

function ConsoleHeader({
  name,
  status,
  center,
  relayed = false,
  children,
}: {
  name: string
  status: string
  center?: ReactNode
  relayed?: boolean
  children?: ReactNode
}) {
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-2 border-b bg-background px-3 py-1.5">
      <p className="flex min-w-0 items-center gap-1.5 text-xs">
        <span className="truncate font-medium text-foreground">{name}</span>
        <span className="text-muted-foreground">~</span>
        <StatusBadge tone={serverStatusTone(status)}>{status}</StatusBadge>
        {relayed ? (
          <StatusBadge tone="outline">Relayed through the panel</StatusBadge>
        ) : null}
      </p>
      {center ? (
        <div className="flex items-center justify-center gap-2">{center}</div>
      ) : (
        <span />
      )}
      {children ? (
        <div className="flex shrink-0 items-center justify-end gap-1">
          {children}
        </div>
      ) : (
        <span />
      )}
    </div>
  )
}

function ConsolePlaceholder({
  destructive = false,
  children,
}: {
  destructive?: boolean
  children: ReactNode
}) {
  return (
    <div
      role={destructive ? "alert" : undefined}
      className={`flex min-h-64 flex-1 items-center justify-center bg-muted/40 text-sm ${
        destructive ? "text-destructive" : "text-muted-foreground"
      }`}
    >
      {children}
    </div>
  )
}
