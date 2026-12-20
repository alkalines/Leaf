import { createFileRoute, redirect } from "@tanstack/react-router"

/// Platform configuration now lives in Virtualization Settings and Panel Settings.
export const Route = createFileRoute("/_app/admin/platform")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/settings/virtualization" })
  },
  component: () => null,
})
