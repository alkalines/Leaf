import type { ColumnDef } from "@tanstack/react-table"
import { useMemo } from "react"
import type { ActivityView } from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { AdminPageHeader } from "./common"

/// The global activity feed across servers and accounts.
export function AdminActivityScreen() {
  const columns = useMemo<ColumnDef<DataGridFeatures, ActivityView>[]>(
    () => [
      {
        accessorKey: "at",
        id: "at",
        header: ({ column }) => (
          <DataGridColumnHeader title="When" column={column} visibility />
        ),
        cell: ({ row }) => row.original.at,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "event",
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
        id: "actor",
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
      {
        id: "subjects",
        header: ({ column }) => (
          <DataGridColumnHeader title="Subjects" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.subjects
            .map((subject) => `${subject.kind}:${subject.id}`)
            .join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Activity"
        description="Recorded actions across every server and account."
      />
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
    </div>
  )
}
