import { createFileRoute, redirect } from "@tanstack/react-router"

/// The Billing category opens on Invoices.
export const Route = createFileRoute("/_app/admin/billing/")({
  beforeLoad: () => {
    throw redirect({ to: "/admin/billing/invoices" })
  },
  component: () => null,
})
