import { createFileRoute } from "@tanstack/react-router"
import { BackupsPage } from "@/features/servers/detail/backups-page"

export const Route = createFileRoute("/_app/servers/$serverId/backups")({
  component: ServerBackupsRoute,
})

function ServerBackupsRoute() {
  const { serverId } = Route.useParams()

  return <BackupsPage serverId={serverId} />
}
