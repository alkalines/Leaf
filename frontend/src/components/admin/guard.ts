import type { QueryClient } from "@tanstack/react-query"
import { redirect } from "@tanstack/react-router"
import { requireSession } from "@/features/sessions/guard"
import { type AdminCapability, isCapabilityAvailable } from "./capabilities"
import { canAccessAdmin, canUsePermissions } from "./permissions"

/// The guard for the whole administration area: a signed-in account without
/// administrative permissions goes back to the dashboard.
export async function requireAdminAccess(queryClient: QueryClient) {
  const session = await requireSession(queryClient)

  if (!canAccessAdmin(session)) {
    throw redirect({ to: "/" })
  }

  return session
}

/// The guard for one admin section: an administrator lacking its permission
/// lands on the administration overview instead of the section.
export async function requireAdminPermission(
  queryClient: QueryClient,
  permissions: readonly string[],
) {
  const session = await requireAdminAccess(queryClient)

  if (!canUsePermissions(session, permissions)) {
    throw redirect({ to: "/admin" })
  }

  return session
}

/// The guard for an integration-gated section: the route stays unreachable
/// while its capability is unavailable.
export async function requireAdminCapability(
  queryClient: QueryClient,
  permissions: readonly string[],
  capability: AdminCapability,
) {
  const session = await requireAdminAccess(queryClient)

  if (
    !isCapabilityAvailable(capability) ||
    !canUsePermissions(session, permissions)
  ) {
    throw redirect({ to: "/admin" })
  }

  return session
}
