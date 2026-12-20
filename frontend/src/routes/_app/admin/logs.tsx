import { createFileRoute, redirect } from "@tanstack/react-router"

/// Panel logs now live in Audit Logs.
export const Route = createFileRoute("/_app/admin/logs")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/audit-logs" })
  },
  component: () => null,
})
