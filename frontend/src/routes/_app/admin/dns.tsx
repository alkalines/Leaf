import { createFileRoute, redirect } from "@tanstack/react-router"

/// DNS management now lives under Infrastructure > Network.
export const Route = createFileRoute("/_app/admin/dns")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/network" })
  },
  component: () => null,
})
