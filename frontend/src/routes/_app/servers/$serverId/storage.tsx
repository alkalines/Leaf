import { createFileRoute } from "@tanstack/react-router"
import { StoragePage } from "@/features/servers/detail/storage-page"

export const Route = createFileRoute("/_app/servers/$serverId/storage")({
  component: ServerStorageRoute,
})

function ServerStorageRoute() {
  const { serverId } = Route.useParams()

  return <StoragePage serverId={serverId} />
}
