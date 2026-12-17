import { useQuery } from "@tanstack/react-query"
import { myGrants } from "@/client"
import { keys, toApiError } from "@/lib/api"
import { useSession } from "./hooks"

/// The administrative resources the signed-in account may use.
///
/// The panel answers `/acl/me` with the resources `authorize` allows: an
/// administrator without an assigned ACL keeps every resource, an assigned ACL
/// narrows the list, and a regular account has none. The UI hides what the list
/// omits; the server still refuses the request either way.
export function useGrants() {
  const session = useSession()
  const isAdmin = session.data?.is_admin === true

  return useQuery({
    queryKey: keys.grants,
    enabled: isAdmin,
    queryFn: async () => {
      try {
        const { data } = await myGrants({ throwOnError: true })

        return data ?? { admin: false, resources: [] }
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
}

/// Whether the account holds the administrative resource.
export function hasResource(
  grants: { admin: boolean; resources: string[] } | undefined,
  resource: string,
): boolean {
  return grants?.admin === true && grants.resources.includes(resource)
}
