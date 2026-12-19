import { FitAddon } from "@xterm/addon-fit"
import { Terminal } from "@xterm/xterm"
import {
  type FormEvent,
  type KeyboardEvent,
  useEffect,
  useRef,
  useState,
} from "react"
import "@xterm/xterm/css/xterm.css"
import {
  listServerCommandHistory,
  openServerVncSession,
  sendServerCommand,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { connect, socketUrl } from "@/lib/socket"
import { consolePreferences } from "./console-preferences"

/// The browser console attached to a server.
///
/// A container or a game server gets the xterm console over the panel's
/// websocket, plus a command input that submits through the panel's command
/// endpoint and recalls the server's recent commands with the arrow keys. A VM
/// defaults to the noVNC client attached to the panel's VNC websocket proxy and
/// offers a corner switch to the serial console, which uses the same xterm path
/// as the other kinds. The socket is the panel's, and the panel relays it to
/// the agent, so the browser never reaches a node.
export function Console({
  serverId,
  kind,
  running,
}: {
  serverId: string
  kind: string
  running: boolean
}) {
  const host = useRef<HTMLDivElement | null>(null)
  const terminal = useRef<Terminal | null>(null)
  const [vncError, setVncError] = useState<string | null>(null)
  const [socketError, setSocketError] = useState<string | null>(null)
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

  useEffect(() => {
    if (!usesTerminal || !running || !host.current || session.isPending) {
      return
    }

    let disposed = false
    const term = new Terminal({
      convertEol: true,
      rows,
      fontSize,
      theme: { background: "#0b0b0b" },
    })
    const fit = new FitAddon()
    term.loadAddon(fit)
    term.open(host.current)
    fit.fit()
    if (rows !== undefined) {
      term.resize(term.cols, rows)
    }
    terminal.current = term
    setSocketError(null)

    const socket = connect({
      url: socketUrl(`/api/v1/servers/${serverId}/console`),
      onMessage: (data) => {
        if (data instanceof ArrayBuffer) {
          term.write(new Uint8Array(data))
          return
        }

        term.write(data)
      },
      onOpen: () => {
        if (!disposed) {
          setSocketError(null)
        }
      },
      onClose: () => {
        if (!disposed) {
          setSocketError(
            "The console connection closed unexpectedly. Check the server state and the node connection, then try again.",
          )
        }
      },
    })

    const typed = term.onData((input) => {
      socket.send(input)
    })

    const resize = () => {
      fit.fit()
      if (rows !== undefined) {
        term.resize(term.cols, rows)
      }
    }
    window.addEventListener("resize", resize)

    return () => {
      disposed = true
      window.removeEventListener("resize", resize)
      typed.dispose()
      socket.close()
      term.dispose()
      terminal.current = null
    }
  }, [serverId, usesTerminal, running, session.isPending, rows, fontSize])

  // A different server or a restart starts with an empty command line and
  // history, so a command from one server never leaks into another.
  useEffect(() => {
    if (kind === "vm" || !running) {
      return
    }

    historyServer.current = serverId
    history.current = []
    historyIndex.current = null
    historyLoad.current = null
    setCommand("")
    setCommandError(null)
  }, [serverId, kind, running])

  // A VM's console is the noVNC client over the panel's VNC websocket proxy.
  // The session call returns the password the node expects; the proxy itself
  // opens the node session with the server's stored keymap and password.
  useEffect(() => {
    if (!usesVnc || !running || !host.current) {
      return
    }

    let disposed = false
    let client: { disconnect: () => void } | null = null
    setVncError(null)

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

        const url = socketUrl(`/api/v1/servers/${serverId}/vnc`)
        const rfb = new RFB(host.current, url, {
          credentials: { password: data.password },
        })
        rfb.scaleViewport = true
        rfb.focus()
        client = rfb
      } catch (error) {
        if (!disposed) {
          setVncError(toApiError(error).message)
        }
      }
    }

    void attach()

    return () => {
      disposed = true
      if (client) {
        client.disconnect()
        client = null
      }
    }
  }, [serverId, usesVnc, running])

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
      const { data } = await sendServerCommand({
        path: { id: serverId },
        body: { command: line },
        throwOnError: true,
      })
      const term = terminal.current
      if (term) {
        term.write(`\r\n$ ${line}\r\n`)
        if (data?.output) {
          term.write(data.output)
        }
      }
      history.current = [...history.current, line]
      historyIndex.current = null
      setCommand("")
    } catch (error) {
      setCommandError(toApiError(error).message)
    } finally {
      setSending(false)
    }
  }

  if (kind === "vm") {
    return (
      <div className="relative">
        <div className="absolute top-2 right-2 z-10 flex gap-1">
          <Button
            type="button"
            size="sm"
            variant={mode === "vnc" ? "default" : "outline"}
            aria-pressed={mode === "vnc"}
            onClick={() => setMode("vnc")}
          >
            VNC
          </Button>
          <Button
            type="button"
            size="sm"
            variant={mode === "serial" ? "default" : "outline"}
            aria-pressed={mode === "serial"}
            onClick={() => setMode("serial")}
          >
            Serial
          </Button>
        </div>
        {!running ? (
          <div className="flex h-64 items-center justify-center rounded-lg border bg-muted/40 text-sm text-muted-foreground">
            Start the server to attach a console.
          </div>
        ) : mode === "vnc" ? (
          vncError ? (
            <div
              role="alert"
              className="flex h-64 items-center justify-center rounded-lg border bg-muted/40 text-sm text-destructive"
            >
              {vncError}
            </div>
          ) : (
            <div
              ref={host}
              data-testid="vnc-console"
              className="h-64 overflow-hidden rounded-lg border bg-black"
            />
          )
        ) : (
          <div
            ref={host}
            data-testid="console"
            className="h-64 overflow-hidden rounded-lg border bg-black p-1"
          />
        )}
      </div>
    )
  }

  if (!running) {
    return (
      <div className="flex h-64 items-center justify-center rounded-lg border bg-muted/40 text-sm text-muted-foreground">
        Start the server to attach a console.
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-2">
      {socketError ? (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-destructive/40 bg-card px-3 py-2 text-sm text-destructive"
        >
          <span>{socketError}</span>
          <a href="/settings/activity" className="underline">
            Troubleshooting
          </a>
        </div>
      ) : null}
      <div
        ref={host}
        data-testid="console"
        className="h-64 overflow-hidden rounded-lg border bg-black p-1"
      />
      <form onSubmit={submitCommand} className="flex gap-2">
        <Input
          aria-label="Command"
          placeholder="Send a command to the console"
          value={command}
          disabled={sending}
          onChange={(event) => {
            setCommand(event.target.value)
            historyIndex.current = null
          }}
          onKeyDown={handleHistoryKey}
        />
        <Button type="submit" disabled={sending || command.trim().length === 0}>
          Send
        </Button>
      </form>
      {commandError ? (
        <p role="alert" className="text-sm text-destructive">
          {commandError}
        </p>
      ) : null}
    </div>
  )
}
