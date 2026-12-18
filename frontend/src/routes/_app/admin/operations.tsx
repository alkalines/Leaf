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
import { useTranslation } from "@/lib/i18n"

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
  const { t } = useTranslation()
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

    return data?.data ?? []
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
        title={t("admin.operations.title")}
        description={t("admin.operations.description")}
      />

      <Section
        title={t("admin.operations.tasks")}
        error={tasks.error ?? cancel.error}
      >
        <DataTable
          rows={tasks.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.type"), render: (row) => row.task_type },
            { header: t("common.subject"), render: (row) => row.subject },
            {
              header: t("common.status"),
              render: (row) => (
                <Badge
                  variant={row.status === "failed" ? "destructive" : "default"}
                >
                  {row.status}
                </Badge>
              ),
            },
            {
              header: t("admin.operations.progress"),
              render: (row) => `${row.progress}%`,
            },
            { header: t("common.error"), render: (row) => row.error ?? "" },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={cancel.isPending}
                  onClick={() => cancel.mutate(row.id)}
                >
                  {t("common.cancel")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.operations.alerts")}
        error={alerts.error ?? acknowledge.error}
      >
        <DataTable
          rows={alerts.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.kind"), render: (row) => row.kind },
            {
              header: t("admin.operations.severity"),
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
            { header: t("common.message"), render: (row) => row.message },
            {
              header: t("admin.operations.active"),
              render: (row) => (row.active ? t("common.yes") : t("common.no")),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={acknowledge.isPending || !row.active}
                  onClick={() => acknowledge.mutate(row.id)}
                >
                  {t("admin.operations.acknowledge")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.operations.auditLogs")}
        error={logs.error ?? prune.error}
      >
        <FormRow
          submit={t("admin.operations.pruneBefore")}
          pending={prune.isPending}
          onSubmit={() => prune.mutate(undefined)}
        >
          <Field
            id="prune-before"
            label={t("admin.operations.beforeIso")}
            value={before}
            onChange={setBefore}
            required
          />
        </FormRow>
        <DataTable
          rows={logs.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.action"), render: (row) => row.action },
            { header: t("common.kind"), render: (row) => row.kind },
            { header: t("common.result"), render: (row) => row.result },
            {
              header: t("admin.operations.success"),
              render: (row) => (row.success ? t("common.yes") : t("common.no")),
            },
            { header: t("admin.operations.at"), render: (row) => row.at },
          ]}
        />
      </Section>
    </div>
  )
}
