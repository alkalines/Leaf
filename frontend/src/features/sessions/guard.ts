import type { QueryClient } from "@tanstack/react-query"
import { redirect } from "@tanstack/react-router"
import { getMe, myGrants } from "@/client"
import { keys, toApiError } from "@/lib/api"

/// The account behind the session, or `null` when nobody is logged in.
///
/// Both guards read through this one function and cache under the same key the
/// layout reads, so a guarded navigation costs one request and the screen
/// behind it costs none.
export async function readSession(queryClient: QueryClient) {
  return queryClient.query({
    queryKey: keys.me,
    staleTime: "static",
    queryFn: async () => {
      try {
        const { data } = await getMe({ throwOnError: true })

        return data
      } catch (error) {
        if (toApiError(error).isUnauthenticated) {
          return null
        }

        throw error
      }
    },
  })
}

/// The authenticated layout's guard: no session, no page.
export async function requireSession(queryClient: QueryClient) {
  const session = await readSession(queryClient)

  if (session === null) {
    throw redirect({ to: "/login" })
  }

  return session
}

/// The admin guard: a signed-in account that is not an administrator goes back
/// to the dashboard.
///
/// The panel refuses an admin request either way, so this only keeps a screen
/// the account cannot use out of the way; the API's refusal still decides.
export async function requireAdmin(queryClient: QueryClient) {
  const session = await requireSession(queryClient)

  if (!session.is_admin) {
    throw redirect({ to: "/" })
  }

  return session
}

/// The admin guard for one ACL resource: an administrator without the
/// resource grant goes back to the dashboard, matching the menu that omits
/// the section. The server-side refusal still decides.
export async function requireAdminResource(
  queryClient: QueryClient,
  resource: string,
) {
  const session = await requireAdmin(queryClient)
  const grants = await queryClient.query({
    queryKey: keys.grants,
    staleTime: "static",
    queryFn: async () => {
      try {
        const { data } = await myGrants({ throwOnError: true })

        return data ?? { admin: false, resources: [] }
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  if (grants.admin !== true || !grants.resources.includes(resource)) {
    throw redirect({ to: "/" })
  }

  return session
}
