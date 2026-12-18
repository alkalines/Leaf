import { listAdminActivity } from "@/client"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useList,
  useText,
} from "@/features/admin/kit"
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader } from "./common"

/// The global activity feed across servers and accounts.
export function AdminActivityScreen() {
  const [event, setEvent] = useText()
  const { t } = useTranslation()
  const [actor, setActor] = useText()
  const [server, setServer] = useText()

  const activity = useList(
    ["admin", "activity", event, actor, server],
    async () => {
      const { data } = await listAdminActivity({
        query: {
          event: event.trim() === "" ? undefined : event.trim(),
          actor: actor.trim() === "" ? undefined : actor.trim(),
          server: server.trim() === "" ? undefined : server.trim(),
        },
        throwOnError: true,
      })

      return data?.data ?? []
    },
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.activity.title")}
        description={t("admin.activity.description")}
      />

      <Section title={t("common.filters")}>
        <FormRow
          submit={t("common.applyFilters")}
          pending={false}
          onSubmit={() => {
            void activity.refetch()
          }}
        >
          <Field
            id="activity-event"
            label={t("common.event")}
            value={event}
            onChange={setEvent}
          />
          <Field
            id="activity-actor"
            label={t("admin.activity.actorId")}
            value={actor}
            onChange={setActor}
          />
          <Field
            id="activity-server"
            label={t("admin.activity.serverId")}
            value={server}
            onChange={setServer}
          />
        </FormRow>
      </Section>

      <Section title={t("common.records")} error={activity.error}>
        <DataTable
          rows={activity.data ?? []}
          rowKey={(row) => row.id}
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
            {
              header: t("admin.activity.subjects"),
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
