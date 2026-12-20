import { createFileRoute, redirect } from "@tanstack/react-router"

/// Social logins now live under Authentication with LDAP directory sign-in.
export const Route = createFileRoute("/_app/admin/settings/social-logins")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/settings/authentication" })
  },
  component: () => null,
})
