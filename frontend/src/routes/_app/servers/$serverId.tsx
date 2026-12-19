import { createFileRoute, Outlet } from "@tanstack/react-router"
import {
  ServerAccessProvider,
  useServerAccessQuery,
} from "@/features/servers/access"
import { useServer } from "@/features/servers/detail/server"
import { errorMessage } from "@/features/sessions/hooks"
import { RenderHook } from "@/lib/render-hooks"

export const Route = createFileRoute("/_app/servers/$serverId")({
  component: ServerLayout,
})

/// The server detail layout: loading and error handling shared by every server
/// page, plus the caller's server access for page and control gating. The
/// server header lives on the Console page and the sidebar carries the name,
/// status, and power controls. Server pages are routes; the `server-tabs` hook
/// stays for extensions that registered against the old tab bar.
function ServerLayout() {
  const { serverId } = Route.useParams()
  const server = useServer(serverId)
  const access = useServerAccessQuery(serverId)

  if (server.isError || access.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error ?? access.error)}
      </p>
    )
  }

  if (!server.data || !access.data) {
    return <p className="text-sm text-muted-foreground">Loading</p>
  }

  return (
    <ServerAccessProvider access={access.data}>
      <RenderHook position="server-tabs" serverId={serverId} />
      <Outlet />
    </ServerAccessProvider>
  )
}
