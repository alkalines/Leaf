import { createFileRoute } from "@tanstack/react-router"
import { TransfersPage } from "@/features/servers/detail/transfers"

export const Route = createFileRoute("/_app/servers/$serverId/transfers")({
  component: ServerTransfersRoute,
})

function ServerTransfersRoute() {
  const { serverId } = Route.useParams()

  return <TransfersPage serverId={serverId} />
}
