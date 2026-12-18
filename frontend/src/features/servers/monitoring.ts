import { useQuery } from "@tanstack/react-query"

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

export type UsageSnapshot = Omit<UsagePoint, "label">

export type MonitoringData = {
  current: UsageSnapshot
  series: Record<MonitoringRange, UsagePoint[]>
}

export function formatPercent(value: number): string {
  return value.toFixed(1)
}

export function formatNetwork(inbound: number, outbound: number): string {
  return `${inbound.toFixed(1)} / ${outbound.toFixed(1)}`
}

function hash(input: string): number {
  let value = 0

  for (const character of input) {
    value = (value * 31 + character.charCodeAt(0)) >>> 0
  }

  return value
}

function clampPercent(value: number): number {
  return Math.min(100, Math.max(0, value))
}

function clampNetwork(value: number): number {
  return Math.min(250, Math.max(0, value))
}

function round(value: number): number {
  return Number(value.toFixed(1))
}

function usageAt(position: number): UsageSnapshot {
  return {
    cpu: round(clampPercent(28 + Math.sin(position / 4.2) * 16)),
    memory: round(
      clampPercent(
        48 + Math.sin(position / 6.1 + 1.4) * 14 + Math.cos(position / 13) * 5,
      ),
    ),
    disk: round(clampPercent(56 + Math.sin(position / 18 + 0.7) * 5)),
    networkIn: round(
      clampNetwork(
        46 +
          Math.sin(position / 3.1 + 0.4) * 28 +
          Math.cos(position / 7.3) * 12,
      ),
    ),
    networkOut: round(clampNetwork(18 + Math.sin(position / 5.2 + 2.1) * 11)),
  }
}

function labelsFor(range: MonitoringRange): string[] {
  switch (range) {
    case "month":
      return Array.from({ length: 30 }, (_, index) => `${index + 1}`)
    case "week":
      return ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    case "hour":
      return Array.from(
        { length: 24 },
        (_, index) => `${String(index).padStart(2, "0")}:00`,
      )
    case "minute":
      return Array.from({ length: 60 }, (_, index) => `-${60 - index}s`)
    case "second":
      return Array.from({ length: 30 }, (_, index) =>
        index === 29 ? "now" : `-${29 - index}s`,
      )
  }
}

function seriesFor(
  seed: number,
  range: MonitoringRange,
  liveTick: number,
): UsagePoint[] {
  const labels = labelsFor(range)
  const tick =
    range === "second"
      ? liveTick
      : range === "minute"
        ? Math.floor(liveTick / 60)
        : 0

  return labels.map((label, index) => ({
    label,
    ...usageAt(index + (seed % 17) + tick),
  }))
}

/// Build the mock usage snapshot shared by the sidebar tiles and Monitoring
/// page. The backend has no history endpoint yet; this is the only place that
/// needs replacing when it does.
export function mockMonitoring(
  serverId: string,
  now = Date.now(),
): MonitoringData {
  const seed = hash(serverId)
  const liveTick = Math.floor(now / 1_000)
  const second = seriesFor(seed, "second", liveTick)
  const last = second[second.length - 1]

  return {
    current: {
      cpu: last.cpu,
      memory: last.memory,
      disk: last.disk,
      networkIn: last.networkIn,
      networkOut: last.networkOut,
    },
    series: {
      month: seriesFor(seed, "month", liveTick),
      week: seriesFor(seed, "week", liveTick),
      hour: seriesFor(seed, "hour", liveTick),
      minute: seriesFor(seed, "minute", liveTick),
      second,
    },
  }
}

/// Read one server's usage. The query key is shared so the sidebar tiles and
/// the Monitoring page show the same snapshot while it refreshes each second.
export function useServerMonitoring(serverId: string) {
  return useQuery({
    queryKey: ["server-monitoring", serverId],
    queryFn: async () => mockMonitoring(serverId),
    initialData: () => mockMonitoring(serverId),
    staleTime: 1_000,
    refetchInterval: 1_000,
  })
}
