import { createFileRoute } from "@tanstack/react-router"
import { FirewallPanel } from "@/features/servers/detail/infrastructure"
import { useServer } from "@/features/servers/detail/server"
import { errorMessage } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/servers/$serverId/firewall")({
  component: ServerFirewallRoute,
})

function ServerFirewallRoute() {
  const { serverId } = Route.useParams()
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

  return <FirewallPanel server={server.data} />
}
