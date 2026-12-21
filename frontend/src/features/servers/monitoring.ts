import { useEffect, useRef, useState } from "react"
import { z } from "zod"
import { connect, socketUrl } from "@/lib/socket"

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
  diskUsedBytes: number
  series: Record<MonitoringRange, UsagePoint[]>
}

const MAX_SAMPLES = 3_600
const PUBLISH_INTERVAL_MS = 1_000
const MIB = 1024 * 1024
const GIB = 1024 * 1024 * 1024
const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]

const statsFrameSchema = z.object({
  cpu_centi: z.number(),
  memory_used_mb: z.number(),
  memory_limit_mb: z.number(),
  disk_used_bytes: z.number(),
  rx_bytes: z.number(),
  tx_bytes: z.number(),
  guest_ip: z.string().nullable().optional(),
})

type StatsFrame = z.infer<typeof statsFrameSchema>

type Sample = UsageSnapshot & { at: number }

type Published = {
  at: number
  rxBytes: number
  txBytes: number
}

export function formatPercent(value: number): string {
  return value.toFixed(1)
}

export function formatNetwork(inbound: number, outbound: number): string {
  return `${inbound.toFixed(1)} / ${outbound.toFixed(1)}`
}

function round(value: number): number {
  return Number(value.toFixed(1))
}

function parseStatsFrame(raw: string | ArrayBuffer): StatsFrame | null {
  if (typeof raw !== "string") {
    return null
  }
  try {
    const parsed = statsFrameSchema.safeParse(JSON.parse(raw))

    return parsed.success ? parsed.data : null
  } catch {
    return null
  }
}

function snapshotOf(
  frame: StatsFrame,
  previous: Published | undefined,
  now: number,
  diskGb: number | undefined,
): UsageSnapshot {
  const elapsed = previous ? (now - previous.at) / 1_000 : 0
  const memory =
    frame.memory_limit_mb > 0
      ? Math.min(
          100,
          Math.max(0, (frame.memory_used_mb / frame.memory_limit_mb) * 100),
        )
      : 0
  const diskLimit = (diskGb ?? 0) * GIB
  const disk =
    diskLimit > 0
      ? Math.min(100, Math.max(0, (frame.disk_used_bytes / diskLimit) * 100))
      : 0
  const networkIn =
    previous && elapsed > 0 && frame.rx_bytes >= previous.rxBytes
      ? round((frame.rx_bytes - previous.rxBytes) / elapsed / MIB)
      : 0
  const networkOut =
    previous && elapsed > 0 && frame.tx_bytes >= previous.txBytes
      ? round((frame.tx_bytes - previous.txBytes) / elapsed / MIB)
      : 0

  return {
    cpu: round(frame.cpu_centi / 100),
    memory: round(memory),
    disk: round(disk),
    networkIn,
    networkOut,
    guestIp: frame.guest_ip ?? null,
  }
}

function recentSeries(samples: Sample[], count: number): UsagePoint[] {
  const latest = samples[samples.length - 1]
  if (!latest) {
    return []
  }

  return samples.slice(-count).map((sample) => {
    const age = Math.max(0, Math.round((latest.at - sample.at) / 1_000))

    return {
      label: age === 0 ? "now" : `-${age}s`,
      cpu: sample.cpu,
      memory: sample.memory,
      disk: sample.disk,
      networkIn: sample.networkIn,
      networkOut: sample.networkOut,
    }
  })
}

function bucketedSeries(
  samples: Sample[],
  bucketMs: number,
  labelOf: (at: number) => string,
): UsagePoint[] {
  const buckets = new Map<
    number,
    {
      count: number
      cpu: number
      memory: number
      disk: number
      networkIn: number
      networkOut: number
    }
  >()

  for (const sample of samples) {
    const key = Math.floor(sample.at / bucketMs) * bucketMs
    const bucket = buckets.get(key) ?? {
      count: 0,
      cpu: 0,
      memory: 0,
      disk: 0,
      networkIn: 0,
      networkOut: 0,
    }
    bucket.count += 1
    bucket.cpu += sample.cpu
    bucket.memory += sample.memory
    bucket.disk += sample.disk
    bucket.networkIn += sample.networkIn
    bucket.networkOut += sample.networkOut
    buckets.set(key, bucket)
  }

  return [...buckets.entries()]
    .sort(([left], [right]) => left - right)
    .map(([at, bucket]) => ({
      label: labelOf(at),
      cpu: round(bucket.cpu / bucket.count),
      memory: round(bucket.memory / bucket.count),
      disk: round(bucket.disk / bucket.count),
      networkIn: round(bucket.networkIn / bucket.count),
      networkOut: round(bucket.networkOut / bucket.count),
    }))
}

function seriesOf(samples: Sample[]): Record<MonitoringRange, UsagePoint[]> {
  return {
    month: bucketedSeries(samples, 86_400_000, (at) =>
      String(new Date(at).getDate()),
    ),
    week: bucketedSeries(
      samples,
      86_400_000,
      (at) => WEEKDAYS[new Date(at).getDay()] ?? "",
    ),
    hour: bucketedSeries(samples, 60_000, (at) => {
      const date = new Date(at)

      return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`
    }),
    minute: recentSeries(samples, 60),
    second: recentSeries(samples, 30),
  }
}

/// Read one server's usage from its live stats stream. The stream carries the
/// instance's own readings, so the charts never use host-wide numbers.
export function useServerMonitoring(serverId: string, diskGb?: number) {
  const [data, setData] = useState<MonitoringData>()
  const samples = useRef<Sample[]>([])
  const published = useRef<Published | undefined>(undefined)
  const diskGbRef = useRef(diskGb)
  diskGbRef.current = diskGb

  useEffect(() => {
    samples.current = []
    published.current = undefined
    setData(undefined)
    const socket = connect({
      url: socketUrl(`/api/v1/servers/${serverId}/stats/stream`),
      onMessage: (raw) => {
        const frame = parseStatsFrame(raw)
        if (!frame) {
          return
        }
        const now = Date.now()
        const previous = published.current
        if (previous && now - previous.at < PUBLISH_INTERVAL_MS) {
          return
        }
        const snapshot = snapshotOf(frame, previous, now, diskGbRef.current)
        published.current = {
          at: now,
          rxBytes: frame.rx_bytes,
          txBytes: frame.tx_bytes,
        }
        samples.current = [...samples.current, { ...snapshot, at: now }].slice(
          -MAX_SAMPLES,
        )
        setData({
          current: snapshot,
          diskUsedBytes: frame.disk_used_bytes,
          series: seriesOf(samples.current),
        })
      },
    })

    return () => socket.close()
  }, [serverId])

  return { data }
}
