import { createFileRoute } from "@tanstack/react-router"
import { MountsPage } from "@/features/servers/detail/mounts"

export const Route = createFileRoute("/_app/servers/$serverId/mounts")({
  component: ServerMountsRoute,
})

function ServerMountsRoute() {
  const { serverId } = Route.useParams()

  return <MountsPage serverId={serverId} />
}
