import { createFileRoute } from "@tanstack/react-router"
import { ServersList } from "@/features/servers/list"

export const Route = createFileRoute("/_app/servers/containers")({
  component: () => <ServersList kind="container" />,
})
