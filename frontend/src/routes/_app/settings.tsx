import { createFileRoute, Outlet } from "@tanstack/react-router"

export const Route = createFileRoute("/_app/settings")({
  component: SettingsLayout,
})

function SettingsLayout() {
  return (
    <div className="flex w-full max-w-4xl flex-col gap-4">
      <h1 className="text-xl font-semibold">Settings</h1>
      <Outlet />
    </div>
  )
}
