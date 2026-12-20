import { createFileRoute, redirect } from "@tanstack/react-router"

/// Clustering now lives in Virtualization Settings.
export const Route = createFileRoute("/_app/admin/clustering")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/settings/virtualization" })
  },
  component: () => null,
})
