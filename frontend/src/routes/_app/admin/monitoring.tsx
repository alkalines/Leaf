import { createFileRoute, redirect } from "@tanstack/react-router"

/// Operations supersedes the old monitoring placeholder.
export const Route = createFileRoute("/_app/admin/monitoring")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/operations" })
  },
  component: () => null,
})
