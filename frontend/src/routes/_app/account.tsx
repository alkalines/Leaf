import { createFileRoute, redirect } from "@tanstack/react-router"

/// The account screen moved under settings.
export const Route = createFileRoute("/_app/account")({
  beforeLoad: () => {
    throw redirect({ to: "/settings/account" })
  },
  component: () => null,
})
