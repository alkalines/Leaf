import {
  CartesianGrid,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts"
import { useTranslation } from "@/lib/i18n"

/// One reading of a server's usage, as the page collects it from the stream.
export type Reading = {
  /// CPU in use, as a fraction of one core.
  cpu: number
  /// Memory in use, in megabytes.
  memory: number
  /// Bytes received, in megabytes.
  rx: number
  /// Bytes transmitted, in megabytes.
  tx: number
}

/// The live chart on a server's overview.
///
/// Recharts is the chart library shadcn's chart components wrap, so the panel
/// uses it directly here rather than carrying a second charting dependency.
///
/// Each measure is drawn as its own chart: cores, megabytes, and network
/// share no scale, and a single axis would either flatten one of them or put
/// them on a number the reader has to translate.
export function StatsChart({ readings }: { readings: Reading[] }) {
  const { t } = useTranslation()
  if (readings.length === 0) {
    return (
      <div className="flex h-48 items-center justify-center rounded-lg border bg-muted/40 text-sm text-muted-foreground">
        {t("servers.stats.waiting")}
      </div>
    )
  }

  return (
    <div className="grid gap-4 sm:grid-cols-2" data-testid="stats-chart">
      <Reading
        readings={readings}
        dataKey="cpu"
        label={t("servers.stats.cpu")}
        stroke="var(--c1, #3b82f6)"
      />
      <Reading
        readings={readings}
        dataKey="memory"
        label={t("servers.stats.memory")}
        stroke="var(--c2, #f59e0b)"
      />
      <Reading
        readings={readings}
        dataKey="rx"
        label={t("servers.stats.networkRx")}
        stroke="var(--c3, #10b981)"
      />
      <Reading
        readings={readings}
        dataKey="tx"
        label={t("servers.stats.networkTx")}
        stroke="var(--c4, #8b5cf6)"
      />
    </div>
  )
}

/// One measure over the collected window.
///
/// The scale follows the window: a quiet server would sit on the axis floor
/// under a fixed domain, so each chart tops out a little above its own peak.
function Reading({
  readings,
  dataKey,
  label,
  stroke,
}: {
  readings: Reading[]
  dataKey: keyof Reading
  label: string
  stroke: string
}) {
  // The newest reading is the right edge, so the line grows left to right as
  // the stream ticks instead of jumping when the window fills.
  const data = readings.map((reading, index) => ({ ...reading, index }))
  const peak = Math.max(1, ...readings.map((reading) => reading[dataKey]))

  return (
    <div>
      <p className="mb-1 text-xs text-muted-foreground">{label}</p>
      <div className="h-40 w-full">
        <ResponsiveContainer width="100%" height="100%">
          <LineChart
            data={data}
            margin={{ top: 4, right: 8, bottom: 0, left: 0 }}
          >
            <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
            <XAxis dataKey="index" hide />
            <YAxis
              stroke="var(--muted-foreground)"
              fontSize={11}
              width={40}
              domain={[0, Math.ceil(peak * 1.2)]}
            />
            <Tooltip
              contentStyle={{
                background: "var(--popover)",
                border: "1px solid var(--border)",
                borderRadius: 8,
                fontSize: 12,
              }}
            />
            <Line
              type="monotone"
              dataKey={dataKey}
              name={label}
              stroke={stroke}
              dot={false}
              isAnimationActive={false}
            />
          </LineChart>
        </ResponsiveContainer>
      </div>
    </div>
  )
}
