import { getServer } from "@/client"
import { useQueryData } from "@/features/admin/kit"
import { keys } from "@/lib/api"

/// Read one server, following it while the worker is still provisioning or
/// deleting. The shell, the layout, and every page share this query key, so
/// they read one cached server without repeating the request.
export function useServer(serverId: string) {
  return useQueryData(
    keys.server(serverId),
    async () => {
      const { data } = await getServer({
        path: { id: serverId },
        throwOnError: true,
      })

      return data
    },
    {
      refetchInterval: (query) =>
        query.state.data?.status === "provisioning" ||
        query.state.data?.status === "deleting"
          ? 1_000
          : false,
    },
  )
}
