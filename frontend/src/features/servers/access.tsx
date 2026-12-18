import { useQuery } from "@tanstack/react-query"
import { createContext, type ReactNode, useContext } from "react"
import { getServerAccess } from "@/client"
import { toApiError } from "@/lib/api"

/// What the caller may do on one server, as the panel reports it.
export type ServerAccess = {
  /// Whether the caller holds every server permission as the owner or an
  /// administrator, rather than through a subuser grant.
  fullAccess: boolean
  /// Whether the caller holds one server permission such as `file.read`.
  can: (permission: string) => boolean
  /// Whether the caller holds at least one of the listed permissions.
  canAny: (permissions: readonly string[]) => boolean
}

/// The caller's server permissions, which the interface reads to hide controls
/// the backend would refuse. The backend still enforces every one of them.
export function buildServerAccess(
  fullAccess: boolean,
  permissions: readonly string[],
): ServerAccess {
  const held = new Set(permissions)
  const can = (permission: string) => fullAccess || held.has(permission)

  return {
    fullAccess,
    can,
    canAny: (list) => list.some(can),
  }
}

const ServerAccessContext = createContext<ServerAccess>(
  buildServerAccess(false, []),
)

/// Read the caller's access on one server.
export function useServerAccessQuery(serverId: string) {
  return useQuery({
    queryKey: ["server", serverId, "access"],
    queryFn: async () => {
      try {
        const { data } = await getServerAccess({
          path: { id: serverId },
          throwOnError: true,
        })

        return buildServerAccess(data.full_access, data.permissions)
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
}

/// Provide the caller's access to every tab of the server detail screen.
export function ServerAccessProvider({
  access,
  children,
}: {
  access: ServerAccess
  children: ReactNode
}) {
  return (
    <ServerAccessContext.Provider value={access}>
      {children}
    </ServerAccessContext.Provider>
  )
}

/// The caller's access on the server whose detail screen is open.
export function useServerAccess(): ServerAccess {
  return useContext(ServerAccessContext)
}
