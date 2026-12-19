import type { ColumnDef } from "@tanstack/react-table"
import { useMemo } from "react"
import type { ActivityView } from "@/client"
import { PageHeader } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

/// The operational activity feed for one server.
export function ActivityLogPage({ serverId }: { serverId: string }) {
  const columns = useMemo<ColumnDef<DataGridFeatures, ActivityView>[]>(
    () => [
      {
        id: "at",
        header: ({ column }) => (
          <DataGridColumnHeader title="When" column={column} visibility />
        ),
        cell: ({ row }) => row.original.at,
        minSize: 160,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "event",
        header: ({ column }) => (
          <DataGridColumnHeader title="Event" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.event}</span>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actor_id",
        header: ({ column }) => (
          <DataGridColumnHeader title="Actor" column={column} visibility />
        ),
        cell: ({ row }) => row.original.actor_id ?? "system",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "description",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Description"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.description ?? "",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "ip",
        header: ({ column }) => (
          <DataGridColumnHeader title="IP" column={column} visibility />
        ),
        cell: ({ row }) => row.original.ip ?? "hidden",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
