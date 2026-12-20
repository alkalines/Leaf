import { createFileRoute, redirect } from "@tanstack/react-router"

/// ISOs now live on the Operating Systems screen.
export const Route = createFileRoute("/_app/admin/media/isos")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/servers/operating-systems" })
  },
  component: () => null,
})
