import { createFileRoute } from "@tanstack/react-router"
import { SchedulesPage } from "@/features/servers/detail/schedules"

export const Route = createFileRoute("/_app/servers/$serverId/schedules")({
  component: ServerSchedulesRoute,
})

function ServerSchedulesRoute() {
  const { serverId } = Route.useParams()

  return <SchedulesPage serverId={serverId} />
}
