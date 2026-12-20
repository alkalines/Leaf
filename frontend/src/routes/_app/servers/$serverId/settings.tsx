import { createFileRoute, Navigate } from "@tanstack/react-router"
import { useServerAccess } from "@/features/servers/access"
import { SettingsPage } from "@/features/servers/detail/settings-page"

export const Route = createFileRoute("/_app/servers/$serverId/settings")({
  component: ServerSettingsRoute,
})

function ServerSettingsRoute() {
  const { serverId } = Route.useParams()
  const access = useServerAccess()

  if (
    !access.fullAccess &&
    !access.canAny(["settings.rename", "settings.description"])
  ) {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <SettingsPage serverId={serverId} />
}
