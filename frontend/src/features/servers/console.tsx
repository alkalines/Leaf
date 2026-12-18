import { FitAddon } from "@xterm/addon-fit"
import { Terminal } from "@xterm/xterm"
import { useEffect, useRef, useState } from "react"
import "@xterm/xterm/css/xterm.css"
import { openServerVncSession } from "@/client"
import { Button } from "@/components/ui/button"
import { toApiError } from "@/lib/api"
import { connect, socketUrl } from "@/lib/socket"

/// The browser console attached to a server.
///
/// A container or a game server gets the xterm console over the panel's
/// websocket. A VM defaults to the noVNC client attached to the panel's VNC
/// websocket proxy and offers a corner switch to the serial console, which
/// uses the same xterm path as the other kinds. The socket is the panel's,
/// and the panel relays it to the agent, so the browser never reaches a node.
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
  const [mode, setMode] = useState<"vnc" | "serial">("vnc")
  const usesVnc = kind === "vm" && mode === "vnc"
  const usesTerminal = kind !== "vm" || mode === "serial"

  useEffect(() => {
    if (!usesTerminal || !running || !host.current) {
      return
    }

    const term = new Terminal({
      convertEol: true,
      fontSize: 13,
      theme: { background: "#0b0b0b" },
    })
    const fit = new FitAddon()
    term.loadAddon(fit)
    term.open(host.current)
    fit.fit()
    terminal.current = term

    const socket = connect({
      url: socketUrl(`/api/v1/servers/${serverId}/console`),
      onMessage: (data) => {
        if (data instanceof ArrayBuffer) {
          term.write(new Uint8Array(data))
          return
        }

        term.write(data)
      },
    })

    const typed = term.onData((input) => {
      socket.send(input)
    })

    const resize = () => fit.fit()
    window.addEventListener("resize", resize)

    return () => {
      window.removeEventListener("resize", resize)
      typed.dispose()
      socket.close()
      term.dispose()
      terminal.current = null
    }
  }, [serverId, usesTerminal, running])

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
    <div
      ref={host}
      data-testid="console"
      className="h-64 overflow-hidden rounded-lg border bg-black p-1"
    />
  )
}
