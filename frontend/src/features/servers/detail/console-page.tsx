import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Console } from "@/features/servers/console"
import { ServerPowerActions } from "@/features/servers/power-actions"
import { errorMessage } from "@/features/sessions/hooks"
import { RenderHook } from "@/lib/render-hooks"
import { useServer } from "./server"

/// The server index: only the console. Usage charts live on Monitoring.
export function ConsolePage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)

  if (server.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error)}
      </p>
    )
  }

  if (!server.data) {
    return <p className="text-sm text-muted-foreground">Loading</p>
  }

  const detail = server.data

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-3">
          <h1 className="text-xl font-semibold">{detail.name}</h1>
          <Badge variant={serverStatusTone(detail.status)}>
            {detail.status}
          </Badge>
          {detail.locked ? <Badge variant="secondary">locked</Badge> : null}
          {detail.rescue_enabled ? (
            <Badge variant="secondary">rescue</Badge>
          ) : null}
          {detail.suspended ? (
            <Badge variant="destructive">suspended</Badge>
          ) : null}
        </div>
        <ServerPowerActions server={detail} />
      </div>
      <Card>
        <CardHeader>
          <h2 className="text-base leading-snug font-medium">Console</h2>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          <Console
            serverId={serverId}
            kind={detail.kind}
            running={detail.status === "running"}
          />
          <RenderHook position="console-widgets" serverId={serverId} />
        </CardContent>
      </Card>
    </div>
  )
}
