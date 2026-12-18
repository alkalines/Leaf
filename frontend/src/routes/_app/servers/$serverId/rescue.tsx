import { createFileRoute, Navigate } from "@tanstack/react-router"
import { useServer } from "@/features/servers/detail/server"
import { RescuePanel } from "@/features/servers/detail/settings-sections"
import { errorMessage } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/servers/$serverId/rescue")({
  component: ServerRescueRoute,
})

function ServerRescueRoute() {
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

  if (server.data.kind !== "vm") {
    return <Navigate to="/servers/$serverId" params={{ serverId }} replace />
  }

  return <RescuePanel server={server.data} />
}
