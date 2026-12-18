import { createFileRoute } from "@tanstack/react-router"
import { ConsolePage } from "@/features/servers/detail/console-page"

export const Route = createFileRoute("/_app/servers/$serverId/")({
  component: ServerConsoleRoute,
})

function ServerConsoleRoute() {
  const { serverId } = Route.useParams()

  return <ConsolePage serverId={serverId} />
}
