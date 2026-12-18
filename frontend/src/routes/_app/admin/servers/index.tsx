import { createFileRoute, redirect } from "@tanstack/react-router"

/// The Servers category opens on the VMs screen.
export const Route = createFileRoute("/_app/admin/servers/")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/servers/vms" })
  },
  component: () => null,
})
