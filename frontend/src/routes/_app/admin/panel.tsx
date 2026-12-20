import { createFileRoute, redirect } from "@tanstack/react-router"

/// Panel settings now live in the Settings category.
export const Route = createFileRoute("/_app/admin/panel")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/settings" })
  },
  component: () => null,
})
