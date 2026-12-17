import { createFileRoute } from "@tanstack/react-router"

import { Organization } from "@/components/auth/organization/organization"

export const Route = createFileRoute("/_app/organization/$view")({
  component: OrganizationScreen,
})

function OrganizationScreen() {
  const { view } = Route.useParams()

  return <Organization path={view} />
}
