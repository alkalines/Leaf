import { createFileRoute } from "@tanstack/react-router"

import { Organization } from "@/components/auth/organization/organization"

export const Route = createFileRoute("/_app/organization/$slug/$view")({
  component: OrganizationScreen,
})

function OrganizationScreen() {
  const { slug, view } = Route.useParams()

  return <Organization path={view} organizationSlug={slug} />
}
