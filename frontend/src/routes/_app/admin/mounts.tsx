import { createFileRoute, redirect } from "@tanstack/react-router"

/// Mounts now live in Infrastructure > Storage.
export const Route = createFileRoute("/_app/admin/mounts")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/storage" })
  },
  component: () => null,
})
