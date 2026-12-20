import { createFileRoute } from "@tanstack/react-router"
import { MonitoringPage } from "@/features/servers/monitoring-page"

export const Route = createFileRoute("/_app/servers/$serverId/monitoring")({
  component: ServerMonitoringRoute,
})

function ServerMonitoringRoute() {
  const { serverId } = Route.useParams()

  return <MonitoringPage serverId={serverId} />
}
