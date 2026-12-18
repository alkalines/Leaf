import { createFileRoute, redirect } from "@tanstack/react-router"

/// Media groups are managed from the Operating Systems screen dialog.
export const Route = createFileRoute("/_app/admin/media/groups")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/servers/operating-systems" })
  },
  component: () => null,
})
