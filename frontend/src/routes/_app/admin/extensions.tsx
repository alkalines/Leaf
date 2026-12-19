import { createFileRoute, redirect } from "@tanstack/react-router"

/// Extensions management is deferred to the add-agent-access change.
export const Route = createFileRoute("/_app/admin/extensions")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/settings" })
  },
  component: () => null,
})
