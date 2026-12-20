import { createFileRoute, Navigate } from "@tanstack/react-router"
import { ErrorAlert, LoadingText } from "@/components/interface/primitives"
import { useServerAccess } from "@/features/servers/access"
import { AccessControlPanel } from "@/features/servers/detail/access-control"
import { useServer } from "@/features/servers/detail/server"

export const Route = createFileRoute("/_app/servers/$serverId/access-control")({
  component: ServerAccessControlRoute,
})

function ServerAccessControlRoute() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)
  const access = useServerAccess()

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  if (!access.can("user.read")) {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <AccessControlPanel server={server.data} />
}
