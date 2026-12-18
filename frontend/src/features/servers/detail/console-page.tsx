import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Console } from "@/features/servers/console"
import { errorMessage } from "@/features/sessions/hooks"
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

  return (
    <Card>
      <CardHeader>
        <h2 className="text-base leading-snug font-medium">Console</h2>
      </CardHeader>
      <CardContent>
        <Console
          serverId={serverId}
          kind={server.data.kind}
          running={server.data.status === "running"}
        />
      </CardContent>
    </Card>
  )
}
