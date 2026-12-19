import { createFileRoute, redirect } from "@tanstack/react-router"

/// Audit Logs now lives in Monitoring > Activity Logs.
export const Route = createFileRoute("/_app/admin/audit-logs")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/activity-logs" })
  },
  component: () => null,
})
