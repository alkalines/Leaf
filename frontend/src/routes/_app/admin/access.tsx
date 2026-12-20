import { createFileRoute, redirect } from "@tanstack/react-router"

/// Admin access control now lives in Settings > Access Controls.
export const Route = createFileRoute("/_app/admin/access")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/settings/access-controls" })
  },
  component: () => null,
})
