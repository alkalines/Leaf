import { createFileRoute, redirect } from "@tanstack/react-router"

/// The activity feed now lives in Monitoring > Activity Logs.
export const Route = createFileRoute("/_app/admin/activity")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/activity-logs" })
  },
  component: () => null,
})
