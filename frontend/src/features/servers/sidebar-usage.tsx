import { cn } from "cn"
import { formatNetwork, formatPercent, useServerMonitoring } from "./monitoring"

/// The four live usage tiles under the server name in the server sidebar.
export function SidebarUsage({ serverId }: { serverId: string }) {
  const monitoring = useServerMonitoring(serverId)
  const current = monitoring.data?.current

  return (
    <section aria-label="Server usage" className="grid grid-cols-2 gap-1.5">
      <UsageTile
        label="CPU"
        value={current ? formatPercent(current.cpu) : "—"}
        unit="%"
        tone="text-chart-1"
        testId="usage-cpu-value"
      />
      <UsageTile
        label="RAM"
        value={current ? formatPercent(current.memory) : "—"}
        unit="%"
        tone="text-chart-2"
        testId="usage-memory-value"
      />
      <UsageTile
        label="Disk"
        value={current ? formatPercent(current.disk) : "—"}
        unit="%"
        tone="text-chart-3"
        testId="usage-disk-value"
      />
      <UsageTile
        label="Network"
        value={
          current ? formatNetwork(current.networkIn, current.networkOut) : "—"
        }
        unit="MB/s"
        tone="text-chart-4"
        testId="usage-network-value"
      />
    </section>
  )
}

function UsageTile({
  label,
  value,
  unit,
  tone,
  testId,
}: {
  label: string
  value: string
  unit: string
  tone: string
  testId: string
}) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 rounded-md border bg-background p-2">
      <span className="text-xs text-muted-foreground">{label}</span>
      <span className="flex items-baseline gap-1 whitespace-nowrap">
        <span
          data-testid={testId}
          className={cn("text-sm font-semibold tabular-nums", tone)}
        >
          {value}
        </span>
        <span className="text-[10px] text-muted-foreground">{unit}</span>
      </span>
    </div>
  )
}
