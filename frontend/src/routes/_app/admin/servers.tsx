import { createFileRoute, Outlet } from "@tanstack/react-router"

/// The Servers category layout; each child guards its own permissions.
export const Route = createFileRoute("/_app/admin/servers")({
  component: ServersLayout,
})

function ServersLayout() {
  return <Outlet />
}
