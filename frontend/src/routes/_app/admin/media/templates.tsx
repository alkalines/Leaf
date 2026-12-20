import { createFileRoute, redirect } from "@tanstack/react-router"

/// OS templates now live on the Operating Systems screen.
export const Route = createFileRoute("/_app/admin/media/templates")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/servers/operating-systems" })
  },
  component: () => null,
})
