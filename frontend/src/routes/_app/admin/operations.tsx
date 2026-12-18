import { createFileRoute } from "@tanstack/react-router"
import { acknowledgeAlert, cancelTask, listAlerts, listTasks } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { DataTable, Section, useAction, useList } from "@/features/admin/kit"

export const Route = createFileRoute("/_app/admin/operations")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "monitoring view",
      "log list",
    ])
  },
  component: OperationsScreen,
})

function OperationsScreen() {
  const tasks = useList(["operations", "tasks"], async () => {
    const { data } = await listTasks({ throwOnError: true })

    return data?.data ?? []
  })
  const alerts = useList(["operations", "alerts"], async () => {
    const { data } = await listAlerts({ throwOnError: true })

    return data ?? []
  })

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

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader title="Operations" description="Tasks and alerts." />

      <Section title="Tasks" error={tasks.error ?? cancel.error}>
        <DataTable
          rows={tasks.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Type", render: (row) => row.task_type },
            { header: "Subject", render: (row) => row.subject },
            {
              header: "Status",
              render: (row) => (
                <Badge
                  variant={row.status === "failed" ? "destructive" : "default"}
                >
                  {row.status}
                </Badge>
              ),
            },
            { header: "Progress", render: (row) => `${row.progress}%` },
            { header: "Error", render: (row) => row.error ?? "" },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={cancel.isPending}
                  onClick={() => cancel.mutate(row.id)}
                >
                  Cancel
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section title="Alerts" error={alerts.error ?? acknowledge.error}>
        <DataTable
          rows={alerts.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Kind", render: (row) => row.kind },
            {
              header: "Severity",
              render: (row) => (
                <Badge
                  variant={
                    row.severity === "critical" ? "destructive" : "secondary"
                  }
                >
                  {row.severity}
                </Badge>
              ),
            },
            { header: "Message", render: (row) => row.message },
            { header: "Active", render: (row) => (row.active ? "yes" : "no") },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={acknowledge.isPending || !row.active}
                  onClick={() => acknowledge.mutate(row.id)}
                >
                  Acknowledge
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
