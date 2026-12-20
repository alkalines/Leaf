import { createFileRoute } from "@tanstack/react-router"
import { ActivityLogPage } from "@/features/servers/detail/activity"

export const Route = createFileRoute("/_app/servers/$serverId/activity")({
  component: ServerActivityRoute,
})

function ServerActivityRoute() {
  const { serverId } = Route.useParams()

  return <ActivityLogPage serverId={serverId} />
}
