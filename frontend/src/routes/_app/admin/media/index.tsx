import { createFileRoute, redirect } from "@tanstack/react-router"

/// The media area opens on OS Templates; ISOs and Media Groups are their own
/// administration screens under the Media category.
export const Route = createFileRoute("/_app/admin/media/")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/media/templates" })
  },
  component: () => null,
})
