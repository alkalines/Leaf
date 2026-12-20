import type { ColumnDef } from "@tanstack/react-table"
import { Check, CircleX } from "lucide-react"
import { useMemo } from "react"
import {
  type AlertView,
  acknowledgeAlert,
  cancelTask,
  type TaskView,
} from "@/client"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { StatusBadge } from "@/components/ui/badge"
import { tableColumns } from "@/features/admin/columns"
import { useAction } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

/// Live tasks and alerts: the operational queue shown under Audit Logs.
export function OperationsSection() {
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
    () =>
      tableColumns<TaskView>([
        {
          id: "task_type",
          accessorKey: "task_type",
          title: "Type",
          cell: (row) => <span className="font-medium">{row.task_type}</span>,
          primary: true,
          sorting: true,
          minSize: 120,
        },
        {
          id: "subject",
          title: "Subject",
          cell: (row) => row.subject,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => (
            <StatusBadge
              tone={row.status === "failed" ? "destructive" : "default"}
            >
              {row.status}
            </StatusBadge>
          ),
        },
        {
          id: "progress",
          title: "Progress",
          cell: (row) => `${row.progress}%`,
        },
        {
          id: "error",
          title: "Error",
          cell: (row) => row.error ?? "",
        },
      ]),
    [],
  )

  const alertColumns = useMemo<ColumnDef<DataGridFeatures, AlertView>[]>(
    () =>
      tableColumns<AlertView>([
        {
          id: "kind",
          accessorKey: "kind",
          title: "Kind",
          cell: (row) => <span className="font-medium">{row.kind}</span>,
          primary: true,
          sorting: true,
          minSize: 120,
        },
        {
          id: "severity",
          title: "Severity",
          cell: (row) => (
            <StatusBadge
              tone={row.severity === "critical" ? "destructive" : "secondary"}
            >
              {row.severity}
            </StatusBadge>
          ),
        },
        {
          id: "message",
          title: "Message",
          cell: (row) => row.message,
        },
        {
          id: "active",
          title: "Active",
          cell: (row) => (row.active ? "yes" : "no"),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={cancel.error ?? acknowledge.error} />

      <ResourceTable
        title="Tasks"
        description="Active queued and running tasks. Completed tasks are in Audit Logs."
        columns={taskColumns}
        getRowId={(task) => task.id}
        getRowLabel={(task) => task.task_type}
        queryKey={["operations", "tasks", "active"]}
        query={(request) =>
          fetchPage<TaskView>("/api/v1/tasks", {
            ...request,
            filters: { active: "true" },
          })
        }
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
        query={(request) => fetchPage<AlertView>("/api/v1/alerts", request)}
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
