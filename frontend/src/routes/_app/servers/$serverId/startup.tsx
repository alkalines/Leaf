import { createFileRoute, Navigate } from "@tanstack/react-router"
import { ErrorAlert, LoadingText } from "@/components/interface/primitives"
import { StartupPage } from "@/features/servers/detail/startup"
import { useServer } from "@/features/servers/detail/server"

export const Route = createFileRoute("/_app/servers/$serverId/startup")({
  component: ServerStartupRoute,
})

function ServerStartupRoute() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  if (server.data.kind === "vm") {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <StartupPage serverId={serverId} />
}
