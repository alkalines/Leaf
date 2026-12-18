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

/// The activity feed for one server.
export function ActivityTab({ server }: { server: ServerView }) {
  const [event, setEvent] = useText()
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

      return data ?? []
    },
  )

  return (
    <Section title="Activity" error={activity.error}>
      <FormRow
        submit="Filter"
        pending={false}
        onSubmit={() => {
          void activity.refetch()
        }}
      >
        <Field
          id="server-activity-event"
          label="Event"
          value={event}
          onChange={setEvent}
        />
      </FormRow>
      <DataTable
        rows={activity.data ?? []}
        rowKey={(row) => row.id}
        empty="No activity yet."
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
        ]}
      />
    </Section>
  )
}
