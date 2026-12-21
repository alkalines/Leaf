import type { ReactNode } from "react"
import { listServerAllocations, type AllocationView } from "@/client"
import {
  ErrorAlert,
  LoadingText,
  PageHeader,
} from "@/components/interface/primitives"
import { Badge, StatusBadge, serverStatusTone } from "@/components/ui/badge"
import { Console } from "@/features/servers/console"
import {
  formatPercent,
  useServerMonitoring,
} from "@/features/servers/monitoring"
import { ServerPowerActions } from "@/features/servers/power-actions"
import { useQueryData } from "@/features/admin/kit"
import { allocationAddressLabel } from "@/lib/allocation"
import { keys } from "@/lib/api"

import { useServer } from "./server"

/// The server's allocations response carries the primary flag the generated
/// client does not expose because the node allocations schema shares the name.
type ServerAllocation = AllocationView & { primary?: boolean }

function isPrimaryAllocation(
  allocation: AllocationView,
): allocation is ServerAllocation {
  return "primary" in allocation && allocation.primary === true
}

/// The primary allocation's displayed address, or the first bound allocation
/// when the server has none marked primary.
function usePrimaryAddress(serverId: string, enabled: boolean): string | null {
  const allocations = useQueryData(
    keys.serverAllocations(serverId),
    async () => {
      const { data } = await listServerAllocations({
        path: { id: serverId },
        query: { per_page: 100 },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    { retry: false, enabled },
  )
  const list = allocations.data
  if (!list || list.length === 0) {
    return null
  }

  const primary = list.find(isPrimaryAllocation) ?? list[0]

  return allocationAddressLabel(primary)
}

/// The server index: the console with its details, usage, and power controls.
/// Usage charts live on Monitoring.
export function ConsolePage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const monitoring = useServerMonitoring(serverId, server.data?.disk_gb)
  const address = usePrimaryAddress(serverId, server.data?.kind !== "vm")

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  const detail = server.data
  const running = detail.status === "running"
  const current = monitoring.data?.current
  const addressValue =
    detail.kind === "vm" ? (current?.guestIp ?? null) : address
  const disk = !running
    ? "Offline"
    : monitoring.data
      ? `${(monitoring.data.diskUsedBytes / 1024 ** 3).toFixed(2)} GiB / ${
          detail.disk_gb > 0 ? `${detail.disk_gb} GiB` : "∞"
        }`
      : "—"

  return (
    <div className="flex flex-1 flex-col gap-4">
      <PageHeader
        title="Console"
        actions={<ServerPowerActions server={detail} />}
      />
      <dl className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
        <ConsoleDetail label="Name">{detail.name}</ConsoleDetail>
        <ConsoleDetail label="Status">
          <StatusBadge tone={serverStatusTone(detail.status)}>
            {detail.status}
          </StatusBadge>
          {detail.locked ? <Badge variant="secondary">locked</Badge> : null}
          {detail.rescue_enabled ? (
            <Badge variant="secondary">rescue</Badge>
          ) : null}
          {detail.suspended ? (
            <Badge variant="destructive">suspended</Badge>
          ) : null}
        </ConsoleDetail>
        <ConsoleDetail label="Address">{addressValue ?? "—"}</ConsoleDetail>
        <ConsoleDetail label="CPU">
          {!running
            ? "Offline"
            : current
              ? `${formatPercent(current.cpu)}%`
              : "—"}
        </ConsoleDetail>
        <ConsoleDetail label="Memory">
          {!running
            ? "Offline"
            : current
              ? `${formatPercent(current.memory)}%`
              : "—"}
        </ConsoleDetail>
        <ConsoleDetail label="Disk">{disk}</ConsoleDetail>
      </dl>
      <Console
        serverId={serverId}
        name={detail.name}
        status={detail.status}
        kind={detail.kind}
        running={running}
      />
    </div>
  )
}

function ConsoleDetail({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <div className="flex min-w-0 items-baseline gap-2 rounded-md border bg-background px-3 py-2">
      <dt className="shrink-0 text-xs text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 flex-wrap items-center gap-1.5 text-sm font-medium">
        {children}
      </dd>
    </div>
  )
}
