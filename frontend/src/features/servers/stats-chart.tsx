import {
  CartesianGrid,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts"

/// One reading of a server's usage, as the page collects it from the stream.
export type Reading = {
  /// CPU in use, as a fraction of one core.
  cpu: number
  /// Memory in use, in megabytes.
  memory: number
}

/// The live chart on a server's overview.
///
/// Recharts is the chart library shadcn's chart components wrap, so the panel
/// uses it directly here rather than carrying a second charting dependency.
export function StatsChart({ readings }: { readings: Reading[] }) {
  if (readings.length === 0) {
    return (
      <div className="flex h-48 items-center justify-center rounded-lg border bg-muted/40 text-sm text-muted-foreground">
        Waiting for the first reading.
      </div>
    )
  }

  return (
    <div className="h-48 w-full" data-testid="stats-chart">
      <ResponsiveContainer width="100%" height="100%">
        <LineChart data={readings}>
          <CartesianGrid strokeDasharray="3 3" stroke="var(--border)" />
          <XAxis dataKey="index" hide />
          <YAxis stroke="var(--muted-foreground)" fontSize={11} width={32} />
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
            dataKey="cpu"
            name="CPU (cores)"
            stroke="var(--c1, #3b82f6)"
            dot={false}
            isAnimationActive={false}
          />
          <Line
            type="monotone"
            dataKey="memory"
            name="Memory (MB)"
            stroke="var(--c2, #f59e0b)"
            dot={false}
            isAnimationActive={false}
          />
        </LineChart>
      </ResponsiveContainer>
    </div>
  )
}
