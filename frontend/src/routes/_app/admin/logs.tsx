import { createFileRoute, redirect } from "@tanstack/react-router"

/// Panel logs now live in Monitoring > Activity Logs.
export const Route = createFileRoute("/_app/admin/logs")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/activity-logs" })
  },
  component: () => null,
})
