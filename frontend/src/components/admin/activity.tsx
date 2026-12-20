import type { ColumnDef } from "@tanstack/react-table"
import { useMemo } from "react"
import type { ActivityView } from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

/// The global activity feed across servers and accounts.
export function ActivitySection() {
  const columns = useMemo<ColumnDef<DataGridFeatures, ActivityView>[]>(
    () =>
      tableColumns<ActivityView>([
        {
          id: "at",
          accessorKey: "at",
          title: "When",
          cell: (row) => row.at,
          hideable: false,
        },
        {
          id: "event",
          accessorKey: "event",
          title: "Event",
          cell: (row) => <span className="font-medium">{row.event}</span>,
        },
        {
          id: "actor",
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
        {
          id: "subjects",
          title: "Subjects",
          cell: (row) =>
            row.subjects
              .map((subject) => `${subject.kind}:${subject.id}`)
              .join(", "),
        },
      ]),
    [],
  )

  return (
    <ResourceTable
      title="Activity"
      description="Filter by event, actor, or server to narrow the feed."
      columns={columns}
      getRowId={(row) => row.id}
      getRowLabel={(row) => row.event}
      queryKey={["admin", "activity"]}
      query={(request) =>
        fetchPage<ActivityView>("/api/v1/admin/activity", request)
      }
      searchPlaceholder="Search activity…"
      filters={[
        { key: "event", label: "Event", type: "text" },
        { key: "actor_id", label: "Actor id", type: "text" },
        { key: "description", label: "Description", type: "text" },
        { key: "ip", label: "IP", type: "text" },
      ]}
      showRowActions={false}
    />
  )
}
