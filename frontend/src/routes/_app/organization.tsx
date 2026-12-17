import { createFileRoute, Outlet } from "@tanstack/react-router"

export const Route = createFileRoute("/_app/organization")({
  component: OrganizationLayout,
})

function OrganizationLayout() {
  return (
    <div className="flex w-full max-w-4xl flex-col gap-4">
      <h1 className="text-xl font-semibold">Organization</h1>
      <Outlet />
    </div>
  )
}
