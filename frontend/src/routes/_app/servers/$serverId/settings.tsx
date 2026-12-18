import { createFileRoute } from "@tanstack/react-router"
import { SettingsPage } from "@/features/servers/detail/settings-page"

export const Route = createFileRoute("/_app/servers/$serverId/settings")({
  component: ServerSettingsRoute,
})

function ServerSettingsRoute() {
  const { serverId } = Route.useParams()

  return <SettingsPage serverId={serverId} />
}
