import { createFileRoute } from "@tanstack/react-router"
import {
  acknowledgeAlert,
  cancelTask,
  listAlerts,
  listAuditLogs,
  listTasks,
  pruneAuditLogs,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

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
  const logs = useList(["operations", "logs"], async () => {
    const { data } = await listAuditLogs({ throwOnError: true })

    return data?.data ?? []
  })
  const alerts = useList(["operations", "alerts"], async () => {
    const { data } = await listAlerts({ throwOnError: true })

    return data ?? []
  })

  const invalidate = [
    ["operations", "tasks"],
    ["operations", "logs"],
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
  const [before, setBefore] = useText()
  const prune = useAction(async () => {
    await pruneAuditLogs({ body: { before }, throwOnError: true })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Operations"
        description="Tasks, alerts, and audit logs."
      />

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

      <Section title="Audit logs" error={logs.error ?? prune.error}>
        <FormRow
          submit="Prune before"
          pending={prune.isPending}
          onSubmit={() => prune.mutate(undefined)}
        >
          <Field
            id="prune-before"
            label="Before (ISO timestamp)"
            value={before}
            onChange={setBefore}
            required
          />
        </FormRow>
        <DataTable
          rows={logs.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Action", render: (row) => row.action },
            { header: "Kind", render: (row) => row.kind },
            { header: "Result", render: (row) => row.result },
            {
              header: "Success",
              render: (row) => (row.success ? "yes" : "no"),
            },
            { header: "At", render: (row) => row.at },
          ]}
        />
      </Section>
    </div>
  )
}
