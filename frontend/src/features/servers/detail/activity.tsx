import type { ColumnDef } from "@tanstack/react-table"
import { useMemo } from "react"
import type { ActivityView } from "@/client"
import { PageHeader } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

/// The operational activity feed for one server.
export function ActivityLogPage({ serverId }: { serverId: string }) {
  const columns = useMemo<ColumnDef<DataGridFeatures, ActivityView>[]>(
    () =>
      tableColumns<ActivityView>([
        {
          id: "at",
          title: "When",
          cell: (row) => row.at,
          primary: true,
          minSize: 160,
        },
        {
          id: "event",
          title: "Event",
          cell: (row) => <span className="font-medium">{row.event}</span>,
        },
        {
          id: "actor_id",
          title: "Actor",
          cell: (row) => row.actor_id ?? "system",
        },
        {
          id: "description",
          title: "Description",
          cell: (row) => row.description ?? "",
        },
        {
          id: "ip",
          title: "IP",
          cell: (row) => row.ip ?? "hidden",
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Activity Log"
        description="Operational activity recorded for this server."
      />
      <ResourceTable
        title="Activity"
        description="Events reported for this server."
        columns={columns}
        getRowId={(entry) => entry.id}
        getRowLabel={(entry) => `${entry.event} at ${entry.at}`}
        queryKey={["server", serverId, "activity"]}
        query={(request) =>
          fetchPage<ActivityView>(
            `/api/v1/servers/${serverId}/activity`,
            request,
          )
        }
        searchPlaceholder="Search activity…"
        filters={[
          { key: "event", label: "Event", type: "text" },
          { key: "actor_id", label: "Actor", type: "text" },
          { key: "description", label: "Description", type: "text" },
          { key: "ip", label: "IP", type: "text" },
          { key: "at", label: "When", type: "text" },
        ]}
        showRowActions={false}
        empty="No activity yet."
      />
    </div>
  )
}
