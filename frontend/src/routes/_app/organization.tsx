import { createFileRoute, Outlet } from "@tanstack/react-router"
import { PageHeader } from "@/components/interface/primitives"

export const Route = createFileRoute("/_app/organization")({
  component: OrganizationLayout,
})

function OrganizationLayout() {
  return (
    <div className="flex w-full max-w-4xl flex-col gap-6">
      <PageHeader title="Organization" />
      <Outlet />
    </div>
  )
}
