import { listAdminActivity } from "@/client"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useList,
  useText,
} from "@/features/admin/kit"
import { AdminPageHeader } from "./common"

/// The global activity feed across servers and accounts.
export function AdminActivityScreen() {
  const [event, setEvent] = useText()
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

      return data ?? []
    },
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Activity"
        description="Recorded actions across every server and account, filterable by event, actor, and server."
      />

      <Section title="Filters">
        <FormRow
          submit="Apply filters"
          pending={false}
          onSubmit={() => {
            void activity.refetch()
          }}
        >
          <Field
            id="activity-event"
            label="Event"
            value={event}
            onChange={setEvent}
          />
          <Field
            id="activity-actor"
            label="Actor id"
            value={actor}
            onChange={setActor}
          />
          <Field
            id="activity-server"
            label="Server id"
            value={server}
            onChange={setServer}
          />
        </FormRow>
      </Section>

      <Section title="Records" error={activity.error}>
        <DataTable
          rows={activity.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "When", render: (row) => row.at },
            { header: "Event", render: (row) => row.event },
            {
              header: "Actor",
              render: (row) => row.actor_id ?? "system",
            },
            {
              header: "Description",
              render: (row) => row.description ?? "",
            },
            {
              header: "IP",
              render: (row) => row.ip ?? "hidden",
            },
            {
              header: "Subjects",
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
