import { createFileRoute, redirect } from "@tanstack/react-router"

/// Media now lives under Servers > Operating Systems.
export const Route = createFileRoute("/_app/admin/media/")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/servers/operating-systems" })
  },
  component: () => null,
})
