import { createFileRoute } from "@tanstack/react-router"

import { Settings } from "@/components/auth/settings/settings"

export const Route = createFileRoute("/_app/settings/organizations")({
  component: () => <Settings path="organizations" />,
})
