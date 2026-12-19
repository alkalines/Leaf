import { createFileRoute } from "@tanstack/react-router"
import { NotificationsPage } from "@/features/servers/detail/notifications"

export const Route = createFileRoute("/_app/servers/$serverId/notifications")({
  component: ServerNotificationsRoute,
})

function ServerNotificationsRoute() {
  const { serverId } = Route.useParams()

  return <NotificationsPage serverId={serverId} />
}
