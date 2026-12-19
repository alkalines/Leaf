import { createFileRoute } from "@tanstack/react-router"
import { AllocationsPage } from "@/features/servers/detail/allocations"

export const Route = createFileRoute("/_app/servers/$serverId/allocations")({
  component: ServerAllocationsRoute,
})

function ServerAllocationsRoute() {
  const { serverId } = Route.useParams()

  return <AllocationsPage serverId={serverId} />
}
