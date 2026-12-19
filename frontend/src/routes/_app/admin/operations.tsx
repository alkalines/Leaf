import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { Check, CircleX } from "lucide-react"
import { useMemo } from "react"
import {
  type AlertView,
  acknowledgeAlert,
  cancelTask,
  listAlerts,
  type TaskView,
} from "@/client"
import { AdminPageHeader, ErrorAlert } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge } from "@/components/ui/badge"
import { useAction } from "@/features/admin/kit"
import {
  fetchPage,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { toApiError } from "@/lib/api"

export const Route = createFileRoute("/_app/admin/operations")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "monitoring view",
      "log list",
    ])
  },
  component: OperationsScreen,
})

/// Alerts are returned as a plain array, so page and search them here.
async function fetchAlertsPage(request: PageRequest): Promise<Page<AlertView>> {
  try {
    const { data } = await listAlerts({ throwOnError: true })
    const alerts = data ?? []
    const filteredRows = filterItems(alerts, request.filter)
    const term = request.search?.trim().toLowerCase() ?? ""
    const filtered =
      term === ""
        ? filteredRows
        : filteredRows.filter((alert) =>
            [alert.kind, alert.severity, alert.message].some((value) =>
              value.toLowerCase().includes(term),
            ),
          )
    const start = (request.page - 1) * request.perPage

    return {
      data: filtered.slice(start, start + request.perPage),
      meta: {
        page: request.page,
        per_page: request.perPage,
        total: filtered.length,
      },
    }
  } catch (error) {
    throw toApiError(error)
  }
}

function OperationsScreen() {
  const invalidate = [
    ["operations", "tasks"],
    ["operations", "alerts"],
  ]

  const cancel = useAction(
    (id: string) => cancelTask({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const acknowledge = useAction(
    (id: string) => acknowledgeAlert({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const taskColumns = useMemo<ColumnDef<DataGridFeatures, TaskView>[]>(
    () => [
      {
        accessorKey: "task_type",
        id: "task_type",
        header: ({ column }) => (
          <DataGridColumnHeader title="Type" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.task_type}</span>
        ),
        minSize: 120,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "subject",
        header: ({ column }) => (
          <DataGridColumnHeader title="Subject" column={column} visibility />
        ),
        cell: ({ row }) => row.original.subject,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge
            variant={
              row.original.status === "failed" ? "destructive" : "default"
            }
          >
            {row.original.status}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "progress",
        header: ({ column }) => (
          <DataGridColumnHeader title="Progress" column={column} visibility />
        ),
        cell: ({ row }) => `${row.original.progress}%`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "error",
        header: ({ column }) => (
          <DataGridColumnHeader title="Error" column={column} visibility />
        ),
        cell: ({ row }) => row.original.error ?? "",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const alertColumns = useMemo<ColumnDef<DataGridFeatures, AlertView>[]>(
    () => [
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.kind}</span>
        ),
        minSize: 120,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "severity",
        header: ({ column }) => (
          <DataGridColumnHeader title="Severity" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge
            variant={
              row.original.severity === "critical" ? "destructive" : "secondary"
            }
          >
            {row.original.severity}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "message",
        header: ({ column }) => (
          <DataGridColumnHeader title="Message" column={column} visibility />
        ),
        cell: ({ row }) => row.original.message,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "active",
        header: ({ column }) => (
          <DataGridColumnHeader title="Active" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.active ? "yes" : "no"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader title="Operations" description="Tasks and alerts." />
      <ErrorAlert error={cancel.error ?? acknowledge.error} />

      <ResourceTable
        title="Tasks"
        columns={taskColumns}
        getRowId={(task) => task.id}
        getRowLabel={(task) => task.task_type}
        queryKey={["operations", "tasks"]}
        query={(request) => fetchPage<TaskView>("/api/v1/tasks", request)}
        searchPlaceholder="Search tasks…"
        rowActions={(task) => {
          const actions: RowAction[] = [
            {
              label: "Cancel task",
              icon: CircleX,
              disabled: cancel.isPending,
              onSelect: () => cancel.mutate(task.id),
            },
          ]
          return actions
        }}
      />

      <ResourceTable
        title="Alerts"
        columns={alertColumns}
        getRowId={(alert) => alert.id}
        getRowLabel={(alert) => alert.kind}
        queryKey={["operations", "alerts"]}
        query={fetchAlertsPage}
        searchPlaceholder="Search alerts…"
        rowActions={(alert) => {
          const actions: RowAction[] = [
            {
              label: "Acknowledge alert",
              icon: Check,
              disabled: acknowledge.isPending || !alert.active,
              onSelect: () => acknowledge.mutate(alert.id),
            },
          ]
          return actions
        }}
      />
    </div>
  )
}
