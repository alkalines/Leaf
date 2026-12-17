import { createFileRoute, redirect } from "@tanstack/react-router"

/// Storage supersedes the old volumes placeholder.
export const Route = createFileRoute("/_app/admin/volumes")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/storage" })
  },
  component: () => null,
})
