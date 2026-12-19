import { createFileRoute, Outlet } from "@tanstack/react-router"
import { useServer } from "@/features/servers/detail/server"
import { errorMessage } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/servers/$serverId")({
  component: ServerLayout,
})

/// The server detail layout: loading and error handling shared by every server
/// page. The server header lives on the Console page and the sidebar carries
/// the name, status, and power controls.
function ServerLayout() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)

  if (server.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error)}
      </p>
    )
  }

  if (!server.data) {
    return <p className="text-sm text-muted-foreground">Loading</p>
  }

  return <Outlet />
}
