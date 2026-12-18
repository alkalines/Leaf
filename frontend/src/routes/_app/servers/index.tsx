import { createFileRoute, redirect } from "@tanstack/react-router"

export const Route = createFileRoute("/_app/servers/")({
  beforeLoad: () => {
    throw redirect({ to: "/servers/vms" })
  },
  component: () => null,
})
