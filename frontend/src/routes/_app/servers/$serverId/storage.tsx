import { createFileRoute, Navigate } from "@tanstack/react-router"
import { useServerAccess } from "@/features/servers/access"
import { StoragePage } from "@/features/servers/detail/storage-page"

export const Route = createFileRoute("/_app/servers/$serverId/storage")({
  component: ServerStorageRoute,
})

function ServerStorageRoute() {
  const { serverId } = Route.useParams()
  const access = useServerAccess()

  if (!access.fullAccess && !access.can("mount.read")) {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <StoragePage serverId={serverId} />
}
