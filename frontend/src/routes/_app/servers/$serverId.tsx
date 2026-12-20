import { createFileRoute, Outlet } from "@tanstack/react-router"
import { ErrorAlert, LoadingText } from "@/components/interface/primitives"
import {
  ServerAccessProvider,
  useServerAccessQuery,
} from "@/features/servers/access"
import { useServer } from "@/features/servers/detail/server"

export const Route = createFileRoute("/_app/servers/$serverId")({
  component: ServerLayout,
})

/// The server detail layout: loading and error handling shared by every server
/// page, plus the caller's server access for page and control gating. The
/// server header lives on the Console page and the sidebar carries the name,
/// status, and power controls. Server pages are routes.
function ServerLayout() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)
  const access = useServerAccessQuery(serverId)

  if (server.isError || access.isError) {
    return <ErrorAlert error={server.error ?? access.error} />
  }

  if (!server.data || !access.data) {
    return <LoadingText />
  }

  return (
    <ServerAccessProvider access={access.data}>
      <Outlet />
    </ServerAccessProvider>
  )
}
