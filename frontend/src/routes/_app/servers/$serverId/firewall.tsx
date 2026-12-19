import { createFileRoute, Navigate } from "@tanstack/react-router"
import { useServerAccess } from "@/features/servers/access"
import { FirewallPanel } from "@/features/servers/detail/firewall"
import { useServer } from "@/features/servers/detail/server"
import { errorMessage } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/servers/$serverId/firewall")({
  component: ServerFirewallRoute,
})

function ServerFirewallRoute() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)
  const access = useServerAccess()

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

  if (!access.fullAccess) {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <FirewallPanel server={server.data} />
}
