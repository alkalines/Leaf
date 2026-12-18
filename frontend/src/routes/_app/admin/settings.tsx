import { createFileRoute, Outlet } from "@tanstack/react-router"

/// The Settings category layout; each child guards its own permissions.
export const Route = createFileRoute("/_app/admin/settings")({
  component: SettingsLayout,
})

function SettingsLayout() {
  return <Outlet />
}
