import { useQuery } from "@tanstack/react-query"
import { getServerResources, type StatsMessage } from "@/client"
import { useServer } from "./detail/server"

export type MonitoringRange = "month" | "week" | "hour" | "minute" | "second"

export const MONITORING_RANGES: readonly {
  value: MonitoringRange
  label: string
}[] = [
  { value: "month", label: "Monthly Average" },
  { value: "week", label: "Weekly Average" },
  { value: "hour", label: "Hourly Average" },
  { value: "minute", label: "Minute Average" },
  { value: "second", label: "Second live view" },
]

/// One point in a usage series. CPU, RAM, and disk are percentages; network
/// values are megabytes per second.
export type UsagePoint = {
  label: string
  cpu: number
  memory: number
  disk: number
  networkIn: number
  networkOut: number
}

export type UsageSnapshot = Omit<UsagePoint, "label"> & {
  guestIp: string | null
}

export type MonitoringData = {
  current: UsageSnapshot
  series: Record<MonitoringRange, UsagePoint[]>
}

type Sample = UsagePoint & {
  at: number
  guestIp: string | null
}

type History = {
  samples: Sample[]
  last?: { at: number; rx: number; tx: number }
}

const histories = new Map<string, History>()

const RANGE_WINDOWS_MS: Record<MonitoringRange, number> = {
  month: 30 * 24 * 60 * 60 * 1000,
  week: 7 * 24 * 60 * 60 * 1000,
  hour: 24 * 60 * 60 * 1000,
  minute: 60 * 60 * 1000,
  second: 60 * 1000,
}

export function formatPercent(value: number): string {
  return value.toFixed(1)
}

export function formatNetwork(inbound: number, outbound: number): string {
  return `${inbound.toFixed(1)} / ${outbound.toFixed(1)}`
}

function labelFor(at: number, range: MonitoringRange): string {
  const date = new Date(at)
  if (range === "week" || range === "month") {
    return date.toLocaleDateString(undefined, {
      month: "2-digit",
      day: "2-digit",
    })
  }
  if (range === "hour") {
    return date.toLocaleTimeString(undefined, {
      hour: "2-digit",
      minute: "2-digit",
    })
  }
  return date.toLocaleTimeString(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  })
}

function recordReading(
  serverId: string,
  reading: StatsMessage,
  diskTotalGb: number,
): void {
  const at = Date.now()
  const history = histories.get(serverId) ?? { samples: [] }
  const elapsed = history.last ? (at - history.last.at) / 1000 : 0
  const networkIn =
    history.last && elapsed > 0
      ? Math.max(0, (reading.rx_bytes - history.last.rx) / 1048576 / elapsed)
      : 0
  const networkOut =
    history.last && elapsed > 0
      ? Math.max(0, (reading.tx_bytes - history.last.tx) / 1048576 / elapsed)
      : 0
  const cpu = reading.cpu_centi / 100
  const memory =
    reading.memory_limit_mb > 0
      ? (reading.memory_used_mb / reading.memory_limit_mb) * 100
      : 0
  const disk = diskTotalGb > 0 ? (reading.disk_used_gb / diskTotalGb) * 100 : 0

  history.last = { at, rx: reading.rx_bytes, tx: reading.tx_bytes }
  history.samples.push({
    at,
    label: labelFor(at, "second"),
    cpu,
    memory,
    disk,
    networkIn,
    networkOut,
    guestIp: reading.guest_ip ?? null,
  })
  if (history.samples.length > 300) {
    history.samples.splice(0, history.samples.length - 300)
  }
  histories.set(serverId, history)
}

function pointsFor(
  samples: Sample[],
  range: MonitoringRange,
  now: number,
): UsagePoint[] {
  const cutoff = now - RANGE_WINDOWS_MS[range]
  return samples
    .filter((sample) => sample.at >= cutoff)
    .slice(-60)
    .map((sample) => ({
      label: labelFor(sample.at, range),
      cpu: sample.cpu,
      memory: sample.memory,
      disk: sample.disk,
      networkIn: sample.networkIn,
      networkOut: sample.networkOut,
    }))
}

function monitoringFor(serverId: string): MonitoringData {
  const samples = histories.get(serverId)?.samples ?? []
  const latest = samples.at(-1)
  const current: UsageSnapshot = latest
    ? {
        cpu: latest.cpu,
        memory: latest.memory,
        disk: latest.disk,
        networkIn: latest.networkIn,
        networkOut: latest.networkOut,
        guestIp: latest.guestIp,
      }
    : {
        cpu: 0,
        memory: 0,
        disk: 0,
        networkIn: 0,
        networkOut: 0,
        guestIp: null,
      }
  const now = latest?.at ?? Date.now()
  const series = Object.fromEntries(
    MONITORING_RANGES.map(({ value }) => [
      value,
      pointsFor(samples, value, now),
    ]),
  ) as Record<MonitoringRange, UsagePoint[]>

  return { current, series }
}

/// Read one server's live usage from the node and share the latest reading
/// between the sidebar tiles, the Console page, and the Monitoring page.
export function useServerMonitoring(serverId: string) {
  const server = useServer(serverId)
  const diskTotalGb = server.data?.disk_gb ?? 0
  const query = useQuery({
    queryKey: ["server-monitoring", serverId],
    queryFn: async () => {
      const { data } = await getServerResources({
        path: { id: serverId },
        throwOnError: true,
      })
      if (!data) {
        throw new Error("the node returned no usage reading")
      }
      recordReading(serverId, data, diskTotalGb)
      return monitoringFor(serverId)
    },
    refetchInterval: 1_000,
    retry: false,
    staleTime: 0,
  })
  return { ...query, data: query.data ?? monitoringFor(serverId) }
}
