import { createFileRoute } from "@tanstack/react-router"
import { StartupPage } from "@/features/servers/detail/startup"

export const Route = createFileRoute("/_app/servers/$serverId/startup")({
  component: ServerStartupRoute,
})

function ServerStartupRoute() {
  const { serverId } = Route.useParams()

  return <StartupPage serverId={serverId} />
}
