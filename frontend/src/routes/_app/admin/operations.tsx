import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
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
import { fetchPage, type Page, type PageRequest } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"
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
    const term = request.search?.trim().toLowerCase() ?? ""
    const filtered =
      term === ""
        ? alerts
        : alerts.filter((alert) =>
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
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.task_type}
            actions={[
              {
                label: "Cancel task",
                disabled: cancel.isPending,
                onSelect: () => cancel.mutate(row.original.id),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [cancel.isPending, cancel.mutate],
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
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.kind}
            actions={[
              {
                label: "Acknowledge alert",
                disabled: acknowledge.isPending || !row.original.active,
                onSelect: () => acknowledge.mutate(row.original.id),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [acknowledge.isPending, acknowledge.mutate],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader title="Operations" description="Tasks and alerts." />
      <ErrorAlert error={cancel.error ?? acknowledge.error} />

      <ResourceTable
        title="Tasks"
        columns={taskColumns}
        getRowId={(task) => task.id}
        queryKey={["operations", "tasks"]}
        query={(request) => fetchPage<TaskView>("/api/v1/tasks", request)}
        searchPlaceholder="Search tasks…"
      />

      <ResourceTable
        title="Alerts"
        columns={alertColumns}
        getRowId={(alert) => alert.id}
        queryKey={["operations", "alerts"]}
        query={fetchAlertsPage}
        searchPlaceholder="Search alerts…"
      />
    </div>
  )
}
