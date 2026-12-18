import { createFileRoute, Outlet } from "@tanstack/react-router"

/// The Billing category layout; each child guards its own permissions.
export const Route = createFileRoute("/_app/admin/billing")({
  component: BillingLayout,
})

function BillingLayout() {
  return <Outlet />
}
