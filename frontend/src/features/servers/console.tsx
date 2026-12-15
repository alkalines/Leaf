import { FitAddon } from "@xterm/addon-fit"
import { Terminal } from "@xterm/xterm"
import { useEffect, useRef } from "react"
import "@xterm/xterm/css/xterm.css"
import { connect, socketUrl } from "@/lib/socket"

/// The browser terminal attached to a server.
///
/// A container or a game server gets the real console; a VM gets a placeholder,
/// because noVNC is out of scope for this phase. The socket is the panel's, and
/// the panel relays it to the agent, so the browser never reaches a node.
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

  useEffect(() => {
    if (kind === "vm" || !running || !host.current) {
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
  }, [serverId, kind, running])

  if (kind === "vm") {
    return (
      <div className="flex h-64 items-center justify-center rounded-lg border bg-muted/40 text-sm text-muted-foreground">
        A virtual machine console opens over noVNC, which this phase does not
        ship. Power actions and the specification still work.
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
