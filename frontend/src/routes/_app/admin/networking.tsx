import { createFileRoute, redirect } from "@tanstack/react-router"

/// The network screen owns the old networking placeholder path.
export const Route = createFileRoute("/_app/admin/networking")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/network" })
  },
  component: () => null,
})
