import { createFileRoute, redirect } from "@tanstack/react-router"

/// The legacy registration path redirects to the auth sign-up view.
export const Route = createFileRoute("/register")({
  beforeLoad: () => {
    throw redirect({ to: "/auth/sign-up" })
  },
  component: () => null,
})
