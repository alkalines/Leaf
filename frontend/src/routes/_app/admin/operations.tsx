import { createFileRoute, redirect } from "@tanstack/react-router"

/// Operations now lives in Monitoring > Activity Logs.
export const Route = createFileRoute("/_app/admin/operations")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/activity-logs" })
  },
  component: () => null,
})
