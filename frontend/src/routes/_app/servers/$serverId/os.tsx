import { createFileRoute, Navigate } from "@tanstack/react-router"
import { ErrorAlert, LoadingText } from "@/components/interface/primitives"
import { useServerAccess } from "@/features/servers/access"
import { OperatingSystemPanel } from "@/features/servers/detail/os"
import { useServer } from "@/features/servers/detail/server"

export const Route = createFileRoute("/_app/servers/$serverId/os")({
  component: ServerOperatingSystemRoute,
})

function ServerOperatingSystemRoute() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)
  const access = useServerAccess()

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  if (
    server.data.kind !== "vm" ||
    (!access.fullAccess && !access.can("settings.reinstall"))
  ) {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <OperatingSystemPanel server={server.data} />
}
