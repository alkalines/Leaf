import type { ServerView } from "@/client"
import { listServerActivity } from "@/client"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useList,
  useText,
} from "@/features/admin/kit"
import { useTranslation } from "@/lib/i18n"

/// The activity feed for one server.
export function ActivityTab({ server }: { server: ServerView }) {
  const [event, setEvent] = useText()
  const { t } = useTranslation()
  const activity = useList(
    ["server", server.id, "activity", event],
    async () => {
      const { data } = await listServerActivity({
        path: { id: server.id },
        query: {
          event: event.trim() === "" ? undefined : event.trim(),
        },
        throwOnError: true,
      })

      return data?.data ?? []
    },
  )

  return (
    <Section title={t("servers.activity.title")} error={activity.error}>
      <FormRow
        submit={t("servers.activity.filter")}
        pending={false}
        onSubmit={() => {
          void activity.refetch()
        }}
      >
        <Field
          id="server-activity-event"
          label={t("common.event")}
          value={event}
          onChange={setEvent}
        />
      </FormRow>
      <DataTable
        rows={activity.data ?? []}
        rowKey={(row) => row.id}
        empty={t("servers.activity.empty")}
        columns={[
          { header: t("common.when"), render: (row) => row.at },
          { header: t("common.event"), render: (row) => row.event },
          {
            header: t("common.actor"),
            render: (row) => row.actor_id ?? t("common.system"),
          },
          {
            header: t("common.description"),
            render: (row) => row.description ?? "",
          },
          {
            header: t("common.ip"),
            render: (row) => row.ip ?? t("common.hidden"),
          },
        ]}
      />
    </Section>
  )
}
