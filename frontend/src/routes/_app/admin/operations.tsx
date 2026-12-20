import { createFileRoute, redirect } from "@tanstack/react-router"

/// Live tasks and alerts now live in Audit Logs.
export const Route = createFileRoute("/_app/admin/operations")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/audit-logs" })
  },
  component: () => null,
})
