import { createFileRoute, redirect } from "@tanstack/react-router"

/// Operational activity is part of Audit Logs.
export const Route = createFileRoute("/_app/admin/activity")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/audit-logs" })
  },
  component: () => null,
})
