import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { getPanelHealth, refreshPanelHealth } from "@/client"
import { Badge, type BadgeVariant } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { DataTable, Section } from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader } from "./common"

function healthTone(status: string): BadgeVariant {
  switch (status) {
    case "ok":
      return "default"
    case "warning":
      return "outline"
    case "failed":
      return "destructive"
    default:
      return "secondary"
  }
}

/// The panel health checks and a refresh action.
export function HealthScreen() {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
  const health = useQuery({
    queryKey: ["admin", "health"],
    queryFn: async () => {
      try {
        const { data } = await getPanelHealth({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
  const refresh = useMutation({
    mutationFn: async () => {
      const { data } = await refreshPanelHealth({ throwOnError: true })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["admin", "health"], data)
    },
  })

  const report = health.data

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.health.title")}
        description={t("admin.health.description")}
        actions={
          <Button
            variant="outline"
            disabled={refresh.isPending}
            onClick={() => refresh.mutate(undefined)}
          >
            {refresh.isPending
              ? t("common.refreshing")
              : t("admin.health.refresh")}
          </Button>
        }
      />

      {(health.error ?? refresh.error) ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(health.error ?? refresh.error)}
        </p>
      ) : null}

      <Section
        title={t("admin.health.overall")}
        description={
          report
            ? t("admin.health.checkedAt", { time: report.checked_at })
            : t("admin.health.loadingChecks")
        }
      >
        {report ? (
          <div className="flex items-center gap-3">
            <Badge variant={healthTone(report.status)}>{report.status}</Badge>
            <span className="text-sm text-muted-foreground">
              {t("admin.health.summary", {
                failed: report.checks.filter(
                  (check) => check.status === "failed",
                ).length,
                warnings: report.checks.filter(
                  (check) => check.status === "warning",
                ).length,
              })}
            </span>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">{t("common.loading")}</p>
        )}
      </Section>

      <Section title={t("admin.health.checks")} error={health.error}>
        <DataTable
          rows={report?.checks ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("admin.health.check"), render: (row) => row.title },
            {
              header: t("common.status"),
              render: (row) => (
                <Badge variant={healthTone(row.status)}>{row.status}</Badge>
              ),
            },
            { header: t("common.message"), render: (row) => row.message },
          ]}
        />
      </Section>
    </div>
  )
}
