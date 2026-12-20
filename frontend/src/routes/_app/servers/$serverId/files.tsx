import { createFileRoute } from "@tanstack/react-router"
import { FilesPage } from "@/features/servers/detail/files"

export const Route = createFileRoute("/_app/servers/$serverId/files")({
  component: ServerFilesRoute,
})

function ServerFilesRoute() {
  const { serverId } = Route.useParams()

  return <FilesPage serverId={serverId} />
}
