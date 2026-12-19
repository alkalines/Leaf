import { createFileRoute } from "@tanstack/react-router"
import { acknowledgeAlert, cancelTask, listAlerts, listTasks } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { DataTable, Section, useAction, useList } from "@/features/admin/kit"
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
  const alerts = useList(["operations", "alerts"], async () => {
    const { data } = await listAlerts({ throwOnError: true })

    return data?.data ?? []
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
    </div>
  )
}
