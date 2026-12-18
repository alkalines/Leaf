import type { ServerView } from "@/client"
import {
  createWebhook,
  deleteWebhook,
  listWebhooks,
  testWebhook,
} from "@/client"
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

function splitEvents(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

/// Webhooks scoped to one server. Only administrators see this tab, because
/// the webhook endpoints require the administrative log permission.
export function WebhooksTab({ server }: { server: ServerView }) {
  const [name, setName] = useText()
  const [endpoint, setEndpoint] = useText()
  const [events, setEvents] = useText("server:power.start")
  const [secret, setSecret] = useText()

  const webhooks = useList(["server", server.id, "webhooks"], async () => {
    const { data } = await listWebhooks({ throwOnError: true })

    return (data ?? []).filter(
      (webhook) =>
        webhook.scope === "server" && webhook.server_id === server.id,
    )
  })
  const invalidate = [["server", server.id, "webhooks"]]
  const create = useAction(async () => {
    await createWebhook({
      body: {
        name,
        endpoint,
        events: splitEvents(events),
        secret,
        scope: "server",
        server_id: server.id,
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteWebhook({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const test = useAction(
    (id: string) => testWebhook({ path: { id }, throwOnError: true }),
    invalidate,
  )

  return (
    <Section
      title="Webhooks"
      description="Deliveries for events on this server."
      error={webhooks.error ?? create.error ?? remove.error ?? test.error}
    >
      <FormRow
        submit="Create webhook"
        pending={create.isPending}
        onSubmit={() => create.mutate(undefined)}
      >
        <Field
          id="server-webhook-name"
          label="Name"
          value={name}
          onChange={setName}
          required
        />
        <Field
          id="server-webhook-endpoint"
          label="Endpoint URL"
          value={endpoint}
          onChange={setEndpoint}
          required
        />
        <Field
          id="server-webhook-events"
          label="Events (comma-separated)"
          value={events}
          onChange={setEvents}
          required
        />
        <Field
          id="server-webhook-secret"
          label="Signing secret"
          type="password"
          value={secret}
          onChange={setSecret}
          required
        />
      </FormRow>
      <DataTable
        rows={webhooks.data ?? []}
        rowKey={(row) => row.id}
        empty="No webhooks for this server."
        columns={[
          { header: "Name", render: (row) => row.name },
          { header: "Endpoint", render: (row) => row.endpoint },
          { header: "Events", render: (row) => row.events.join(", ") },
          {
            header: "",
            render: (row) => (
              <div className="flex flex-nowrap gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  disabled={test.isPending}
                  onClick={() => test.mutate(row.id)}
                >
                  Test
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(row.id)}
                >
                  Delete
                </Button>
              </div>
            ),
          },
        ]}
      />
    </Section>
  )
}
