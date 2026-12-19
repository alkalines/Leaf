import { createFileRoute } from "@tanstack/react-router"
import { WebhooksPage } from "@/features/servers/detail/webhooks"

export const Route = createFileRoute("/_app/servers/$serverId/webhooks")({
  component: ServerWebhooksRoute,
})

function ServerWebhooksRoute() {
  const { serverId } = Route.useParams()

  return <WebhooksPage serverId={serverId} />
}
