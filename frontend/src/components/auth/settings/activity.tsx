import { listAccountActivity } from "@/client"
import { PageHeader } from "@/components/interface/primitives"
import { DataTable, Section, useList } from "@/features/admin/kit"
import { useTranslation } from "@/lib/i18n"

/// The signed-in account's own activity feed.
export function AccountActivity() {
  const { t } = useTranslation()
  const activity = useList(["account", "activity"], async () => {
    const { data } = await listAccountActivity({ throwOnError: true })

    return data?.data ?? []
  })

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title={t("auth.activity.title")}
        description={t("auth.activity.description")}
      />
      <Section title={t("auth.activity.recent")} error={activity.error}>
        <DataTable
          rows={activity.data ?? []}
          rowKey={(row) => row.id}
          empty={t("auth.activity.empty")}
          columns={[
            { header: t("common.when"), render: (row) => row.at },
            { header: t("common.event"), render: (row) => row.event },
            {
              header: t("common.description"),
              render: (row) => row.description ?? "",
            },
            {
              header: t("auth.activity.subjects"),
              render: (row) =>
                row.subjects
                  .map((subject) => `${subject.kind}:${subject.id}`)
                  .join(", "),
            },
          ]}
        />
      </Section>
    </div>
  )
}
