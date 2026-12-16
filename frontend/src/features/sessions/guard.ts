import type { QueryClient } from "@tanstack/react-query"
import { redirect } from "@tanstack/react-router"
import { getMe } from "@/client"
import { keys, toApiError } from "@/lib/api"

/// The account behind the session, or `null` when nobody is logged in.
///
/// Both guards read through this one function and cache under the same key the
/// layout reads, so a guarded navigation costs one request and the screen
/// behind it costs none.
export async function readSession(queryClient: QueryClient) {
  return queryClient.query({
    queryKey: keys.me,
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
///
/// The requested location travels as `redirectTo`, so the sign-in screen can
/// send the account back where it was heading once it authenticates.
export async function requireSession(
  queryClient: QueryClient,
  redirectTo?: string,
) {
  const session = await readSession(queryClient)

  if (session === null) {
    throw redirect({
      to: "/auth/sign-in",
      search: redirectTo === undefined ? {} : { redirectTo },
    })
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
