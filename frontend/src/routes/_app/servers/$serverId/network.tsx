import { createFileRoute, Navigate } from "@tanstack/react-router"
import { useServerAccess } from "@/features/servers/access"
import { NetworkPage } from "@/features/servers/detail/network"

export const Route = createFileRoute("/_app/servers/$serverId/network")({
  component: ServerNetworkRoute,
})

function ServerNetworkRoute() {
  const { serverId } = Route.useParams()
  const access = useServerAccess()

  if (!access.fullAccess && !access.can("allocation.read")) {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <NetworkPage serverId={serverId} />
}
