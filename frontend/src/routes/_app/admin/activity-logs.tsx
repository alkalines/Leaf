import { createFileRoute, redirect } from "@tanstack/react-router"

/// The unified log history now lives at Audit Logs.
export const Route = createFileRoute("/_app/admin/activity-logs")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/audit-logs" })
  },
  component: () => null,
})
