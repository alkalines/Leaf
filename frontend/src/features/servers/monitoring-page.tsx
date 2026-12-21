import { useState } from "react"
import { Area, AreaChart, CartesianGrid, XAxis, YAxis } from "recharts"
import { LoadingText } from "@/components/interface/primitives"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import {
  type ChartConfig,
  ChartContainer,
  ChartTooltip,
  ChartTooltipContent,
} from "@/components/ui/chart"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { useServer } from "./detail/server"
import {
  formatNetwork,
  formatPercent,
  MONITORING_RANGES,
  type MonitoringRange,
  type UsagePoint,
  useServerMonitoring,
} from "./monitoring"

const chartConfig = {
  cpu: { label: "CPU (%)", color: "var(--chart-1)" },
  memory: { label: "RAM (%)", color: "var(--chart-2)" },
  disk: { label: "Disk usage (%)", color: "var(--chart-3)" },
  networkIn: { label: "Network in (MB/s)", color: "var(--chart-4)" },
  networkOut: { label: "Network out (MB/s)", color: "var(--chart-5)" },
} satisfies ChartConfig

type MetricKey = keyof typeof chartConfig

function isMonitoringRange(value: string): value is MonitoringRange {
  return MONITORING_RANGES.some((option) => option.value === value)
}

/// The server Monitoring page: stacked usage charts over a selectable range,
/// fed by the server's live stats stream.
export function MonitoringPage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const monitoring = useServerMonitoring(serverId, server.data?.disk_gb)
  const [range, setRange] = useState<MonitoringRange>("hour")
  const data = monitoring.data

  if (!data) {
    return <LoadingText />
  }

  const points = data.series[range]

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-xl font-semibold">Monitoring</h2>
        <Select
          value={range}
          onValueChange={(value) => {
            if (isMonitoringRange(value)) {
              setRange(value)
            }
          }}
        >
          <SelectTrigger aria-label="Time range" className="w-44">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {MONITORING_RANGES.map((option) => (
              <SelectItem key={option.value} value={option.value}>
                {option.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      <div className="flex flex-col gap-4">
        <UsageChart
          chartId="cpu"
          title="CPU"
          points={points}
          metrics={["cpu"]}
          value={formatPercent(data.current.cpu)}
          unit="%"
          testId="monitoring-cpu-value"
        />
        <UsageChart
          chartId="memory"
          title="RAM"
          points={points}
          metrics={["memory"]}
          value={formatPercent(data.current.memory)}
          unit="%"
          testId="monitoring-memory-value"
        />
        <UsageChart
          chartId="disk"
          title="Disk usage"
          points={points}
          metrics={["disk"]}
          value={formatPercent(data.current.disk)}
          unit="%"
          testId="monitoring-disk-value"
        />
        <UsageChart
          chartId="network"
          title="Network"
          points={points}
          metrics={["networkIn", "networkOut"]}
          value={formatNetwork(data.current.networkIn, data.current.networkOut)}
          unit="MB/s"
          testId="monitoring-network-value"
        />
      </div>
    </div>
  )
}

function UsageChart({
  chartId,
  title,
  points,
  metrics,
  value,
  unit,
  testId,
}: {
  chartId: string
  title: string
  points: UsagePoint[]
  metrics: readonly MetricKey[]
  value: string
  unit: string
  testId: string
}) {
  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex flex-wrap items-baseline justify-between gap-2">
          <span>{title}</span>
          <span className="text-sm font-medium tabular-nums">
            <span data-testid={testId}>{value}</span>
            <span className="ml-1 text-xs font-normal text-muted-foreground">
              {unit}
            </span>
          </span>
        </CardTitle>
      </CardHeader>
      <CardContent>
        <ChartContainer
          config={chartConfig}
          className="h-48 w-full aspect-auto"
        >
          <AreaChart
            accessibilityLayer
            data={points}
            margin={{ top: 12, right: 8, bottom: 0, left: 8 }}
          >
            <defs>
              {metrics.map((metric) => (
                <linearGradient
                  key={metric}
                  id={`monitoring-${chartId}-${metric}`}
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="1"
                >
                  <stop
                    offset="5%"
                    stopColor={`var(--color-${metric})`}
                    stopOpacity={0.5}
                  />
                  <stop
                    offset="95%"
                    stopColor={`var(--color-${metric})`}
                    stopOpacity={0.05}
                  />
                </linearGradient>
              ))}
            </defs>
            <CartesianGrid vertical={false} strokeDasharray="3 3" />
            <XAxis
              dataKey="label"
              tickLine={false}
              axisLine={false}
              tickMargin={8}
              interval="preserveStartEnd"
            />
            <YAxis
              width={40}
              tickLine={false}
              axisLine={false}
              tickMargin={4}
            />
            <ChartTooltip
              cursor={false}
              content={<ChartTooltipContent indicator="dot" />}
            />
            {metrics.map((metric) => (
              <Area
                key={metric}
                dataKey={metric}
                type="natural"
                fill={`url(#monitoring-${chartId}-${metric})`}
                stroke={`var(--color-${metric})`}
                strokeWidth={2}
                isAnimationActive={false}
              />
            ))}
          </AreaChart>
        </ChartContainer>
      </CardContent>
    </Card>
  )
}
