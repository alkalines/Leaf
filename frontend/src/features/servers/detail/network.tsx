import {
  ErrorAlert,
  LoadingText,
  PageHeader,
} from "@/components/interface/primitives"
import { useServerAccess } from "@/features/servers/access"

import { AllocationsSection } from "./allocations"
import { FirewallPanel } from "./firewall"
import { useServer } from "./server"

/// The server Network page: the firewall rules and network allocations as
/// stacked sections, each rendered only when the caller's access allows it.
export function NetworkPage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const access = useServerAccess()

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  return (
    <div className="flex flex-col gap-6">
      <PageHeader
        title="Network"
        description="Firewall rules and network allocations for this server."
      />
      {access.fullAccess ? <FirewallPanel server={server.data} /> : null}
      {access.can("allocation.read") ? (
        <AllocationsSection serverId={serverId} />
      ) : null}
    </div>
  )
}
