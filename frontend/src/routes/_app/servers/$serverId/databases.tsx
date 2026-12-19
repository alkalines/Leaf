import { createFileRoute } from "@tanstack/react-router"
import { DatabasesPage } from "@/features/servers/detail/databases"

export const Route = createFileRoute("/_app/servers/$serverId/databases")({
  component: ServerDatabasesRoute,
})

function ServerDatabasesRoute() {
  const { serverId } = Route.useParams()

  return <DatabasesPage serverId={serverId} />
}
