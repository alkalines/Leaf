import { createFileRoute, redirect } from "@tanstack/react-router"

/// The legacy login path redirects to the auth sign-in view.
export const Route = createFileRoute("/login")({
  beforeLoad: () => {
    throw redirect({ to: "/auth/sign-in" })
  },
  component: () => null,
})
