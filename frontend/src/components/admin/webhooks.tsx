import { useState } from "react"
import {
  createWebhook,
  deleteWebhook,
  listWebhookDeliveries,
  listWebhookEvents,
  listWebhooks,
  listWebhookTypes,
  replicateWebhook,
  restoreWebhook,
  testWebhook,
  type WebhookView,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { AdminPageHeader } from "./common"

function splitEvents(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

function parseHeaders(value: string): Record<string, string> {
  const headers: Record<string, string> = {}
  for (const line of value.split("\n")) {
    const separator = line.indexOf(":")
    if (separator > 0) {
      headers[line.slice(0, separator).trim()] = line
        .slice(separator + 1)
        .trim()
    }
  }
  return headers
}

/// Webhook configurations, catalogs, test deliveries, and delivery history.
export function WebhooksScreen() {
  const [name, setName] = useText()
  const [description, setDescription] = useText()
  const [endpoint, setEndpoint] = useText()
  const [scope, setScope] = useText("global")
  const [serverId, setServerId] = useText()
  const [webhookType, setWebhookType] = useText("generic")
  const [events, setEvents] = useText()
  const [secret, setSecret] = useText()
  const [payloadTemplate, setPayloadTemplate] = useText()
  const [headers, setHeaders] = useText()
  const [selectedId, setSelectedId] = useState<string | null>(null)

  const webhooks = useList(["admin", "webhooks"], async () => {
    const { data } = await listWebhooks({
      query: { include_deleted: true },
      throwOnError: true,
    })

    return data ?? []
  })
  const types = useList(["admin", "webhook-types"], async () => {
    const { data } = await listWebhookTypes({ throwOnError: true })

    return data ?? []
  })
  const catalogEvents = useList(
    ["admin", "webhook-events", scope],
    async () => {
      const { data } = await listWebhookEvents({
        query: { scope },
        throwOnError: true,
      })

      return data ?? []
    },
  )
  const deliveries = useList(
    ["admin", "webhooks", selectedId, "deliveries"],
    async () => {
      if (selectedId === null) {
        return []
      }
      const { data } = await listWebhookDeliveries({
        path: { id: selectedId },
        throwOnError: true,
      })

      return data ?? []
    },
  )

  const invalidate = [["admin", "webhooks"]]
  const create = useAction(async () => {
    await createWebhook({
      body: {
        name,
        description: description.trim() === "" ? null : description,
        endpoint,
        events: splitEvents(events),
        type: webhookType,
        payload_template:
          payloadTemplate.trim() === "" ? null : payloadTemplate,
        headers: parseHeaders(headers),
        secret,
        scope,
        server_id: scope === "server" ? serverId.trim() : null,
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteWebhook({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const restore = useAction(
    (id: string) => restoreWebhook({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const replicate = useAction(
    (id: string) => replicateWebhook({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const test = useAction(
    (id: string) => testWebhook({ path: { id }, throwOnError: true }),
    invalidate,
  )

  function select(webhook: WebhookView) {
    setSelectedId(webhook.id)
  }

  const failure =
    webhooks.error ??
    types.error ??
    catalogEvents.error ??
    deliveries.error ??
    create.error ??
    remove.error ??
    restore.error ??
    replicate.error ??
    test.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Webhooks"
        description="Outbound webhook configurations, event catalogs, test deliveries, and delivery history."
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Section title="Create webhook" error={create.error}>
        <FormRow
          submit="Create webhook"
          pending={create.isPending}
          onSubmit={() => create.mutate(undefined)}
        >
          <Field
            id="webhook-name"
            label="Name"
            value={name}
            onChange={setName}
            required
          />
          <Field
            id="webhook-description"
            label="Description"
            value={description}
            onChange={setDescription}
          />
          <Field
            id="webhook-endpoint"
            label="Endpoint URL"
            value={endpoint}
            onChange={setEndpoint}
            required
          />
          <Field
            id="webhook-events"
            label="Events (comma-separated)"
            value={events}
            onChange={setEvents}
            required
          />
          <Field
            id="webhook-secret"
            label="Signing secret"
            type="password"
            value={secret}
            onChange={setSecret}
            required
          />
          <Field
            id="webhook-server"
            label="Server id (for server scope)"
            value={serverId}
            onChange={setServerId}
          />
          <Field
            id="webhook-payload"
            label="Payload template"
            value={payloadTemplate}
            onChange={setPayloadTemplate}
          />
        </FormRow>
        <div className="flex flex-wrap gap-4">
          <div className="flex flex-col gap-1.5">
            <label htmlFor="webhook-scope" className="text-sm font-medium">
              Scope
            </label>
            <SelectInput
              id="webhook-scope"
              value={scope}
              onChange={setScope}
              className="w-40"
            >
              <SelectOption value="global">Global</SelectOption>
              <SelectOption value="server">Server</SelectOption>
            </SelectInput>
          </div>
          <div className="flex flex-col gap-1.5">
            <label htmlFor="webhook-type" className="text-sm font-medium">
              Type
            </label>
            <SelectInput
              id="webhook-type"
              value={webhookType}
              onChange={setWebhookType}
              className="w-48"
            >
              {(types.data ?? []).length === 0 ? (
                <SelectOption value="generic">generic</SelectOption>
              ) : (
                (types.data ?? []).map((entry) => (
                  <SelectOption key={entry.name} value={entry.name}>
                    {entry.name}
                  </SelectOption>
                ))
              )}
            </SelectInput>
          </div>
        </div>
        <div className="flex flex-col gap-1.5">
          <label htmlFor="webhook-headers" className="text-sm font-medium">
            Headers (one Key: Value per line)
          </label>
          <textarea
            id="webhook-headers"
            className="min-h-20 rounded-md border bg-transparent px-3 py-2 text-sm"
            value={headers}
            onChange={(event) => setHeaders(event.target.value)}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Catalog events:{" "}
          {(catalogEvents.data ?? [])
            .map((event) => `${event.name} (${event.label})`)
            .join(", ") || "none"}
        </p>
      </Section>

      <Section title="Webhooks" error={webhooks.error}>
        <DataTable
          rows={webhooks.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Endpoint", render: (row) => row.endpoint },
            { header: "Scope", render: (row) => row.scope },
            { header: "Type", render: (row) => row.type },
            {
              header: "Events",
              render: (row) => row.events.join(", "),
            },
            {
              header: "State",
              render: (row) =>
                row.deleted ? (
                  <Badge variant="destructive">deleted</Badge>
                ) : (
                  <Badge variant="secondary">active</Badge>
                ),
            },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => select(row)}
                  >
                    Deliveries
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={test.isPending}
                    onClick={() => test.mutate(row.id)}
                  >
                    Test
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={replicate.isPending}
                    onClick={() => replicate.mutate(row.id)}
                  >
                    Replicate
                  </Button>
                  {row.deleted ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={restore.isPending}
                      onClick={() => restore.mutate(row.id)}
                    >
                      Restore
                    </Button>
                  ) : (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      Delete
                    </Button>
                  )}
                </span>
              ),
            },
          ]}
        />
      </Section>

      {selectedId ? (
        <Section title="Delivery history" error={deliveries.error}>
          <DataTable
            rows={deliveries.data ?? []}
            rowKey={(row) => row.id}
            columns={[
              { header: "Event", render: (row) => row.event },
              { header: "Host", render: (row) => row.endpoint_host },
              {
                header: "Result",
                render: (row) =>
                  row.success ? (
                    <Badge variant="secondary">delivered</Badge>
                  ) : (
                    <Badge variant="destructive">
                      failed {row.status ?? ""}
                    </Badge>
                  ),
              },
              {
                header: "Error",
                render: (row) => row.error ?? "",
              },
              {
                header: "Attempted",
                render: (row) => row.attempted_at,
              },
            ]}
          />
        </Section>
      ) : null}
    </div>
  )
}
