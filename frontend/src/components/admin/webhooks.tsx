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
import { useTranslation } from "@/lib/i18n"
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
  const { t } = useTranslation()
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

    return data?.data ?? []
  })
  const types = useList(["admin", "webhook-types"], async () => {
    const { data } = await listWebhookTypes({ throwOnError: true })

    return data?.data ?? []
  })
  const catalogEvents = useList(
    ["admin", "webhook-events", scope],
    async () => {
      const { data } = await listWebhookEvents({
        query: { scope },
        throwOnError: true,
      })

      return data?.data ?? []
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

      return data?.data ?? []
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
        title={t("admin.webhooks.title")}
        description={t("admin.webhooks.description")}
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Section title={t("admin.webhooks.create")} error={create.error}>
        <FormRow
          submit={t("admin.webhooks.create")}
          pending={create.isPending}
          onSubmit={() => create.mutate(undefined)}
        >
          <Field
            id="webhook-name"
            label={t("common.name")}
            value={name}
            onChange={setName}
            required
          />
          <Field
            id="webhook-description"
            label={t("common.description")}
            value={description}
            onChange={setDescription}
          />
          <Field
            id="webhook-endpoint"
            label={t("admin.webhooks.endpointUrl")}
            value={endpoint}
            onChange={setEndpoint}
            required
          />
          <Field
            id="webhook-events"
            label={t("admin.webhooks.events")}
            value={events}
            onChange={setEvents}
            required
          />
          <Field
            id="webhook-secret"
            label={t("admin.webhooks.secret")}
            type="password"
            value={secret}
            onChange={setSecret}
            required
          />
          <Field
            id="webhook-server"
            label={t("admin.webhooks.serverId")}
            value={serverId}
            onChange={setServerId}
          />
          <Field
            id="webhook-payload"
            label={t("admin.webhooks.payload")}
            value={payloadTemplate}
            onChange={setPayloadTemplate}
          />
        </FormRow>
        <div className="flex flex-wrap gap-4">
          <div className="flex flex-col gap-1.5">
            <label htmlFor="webhook-scope" className="text-sm font-medium">
              {t("admin.webhooks.scope")}
            </label>
            <SelectInput
              id="webhook-scope"
              value={scope}
              onChange={setScope}
              className="w-40"
            >
              <SelectOption value="global">
                {t("admin.webhooks.global")}
              </SelectOption>
              <SelectOption value="server">
                {t("admin.webhooks.server")}
              </SelectOption>
            </SelectInput>
          </div>
          <div className="flex flex-col gap-1.5">
            <label htmlFor="webhook-type" className="text-sm font-medium">
              {t("common.type")}
            </label>
            <SelectInput
              id="webhook-type"
              value={webhookType}
              onChange={setWebhookType}
              className="w-48"
            >
              {(types.data ?? []).length === 0 ? (
                <SelectOption value="generic">
                  {t("admin.webhooks.generic")}
                </SelectOption>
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
            {t("admin.webhooks.headers")}
          </label>
          <textarea
            id="webhook-headers"
            className="min-h-20 rounded-md border bg-transparent px-3 py-2 text-sm"
            value={headers}
            onChange={(event) => setHeaders(event.target.value)}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          {t("admin.webhooks.catalogEvents")}{" "}
          {(catalogEvents.data ?? [])
            .map((event) => `${event.name} (${event.label})`)
            .join(", ") || t("common.none")}
        </p>
      </Section>

      <Section title={t("admin.webhooks.list")} error={webhooks.error}>
        <DataTable
          rows={webhooks.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("admin.webhooks.endpoint"),
              render: (row) => row.endpoint,
            },
            {
              header: t("admin.webhooks.scope"),
              render: (row) => row.scope,
            },
            { header: t("common.type"), render: (row) => row.type },
            {
              header: t("admin.webhooks.eventsCol"),
              render: (row) => row.events.join(", "),
            },
            {
              header: t("common.state"),
              render: (row) =>
                row.deleted ? (
                  <Badge variant="destructive">
                    {t("admin.webhooks.deleted")}
                  </Badge>
                ) : (
                  <Badge variant="secondary">
                    {t("admin.webhooks.active")}
                  </Badge>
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
                    {t("admin.webhooks.deliveries")}
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={test.isPending}
                    onClick={() => test.mutate(row.id)}
                  >
                    {t("common.test")}
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={replicate.isPending}
                    onClick={() => replicate.mutate(row.id)}
                  >
                    {t("admin.webhooks.replicate")}
                  </Button>
                  {row.deleted ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={restore.isPending}
                      onClick={() => restore.mutate(row.id)}
                    >
                      {t("admin.webhooks.restore")}
                    </Button>
                  ) : (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      {t("common.delete")}
                    </Button>
                  )}
                </span>
              ),
            },
          ]}
        />
      </Section>

      {selectedId ? (
        <Section
          title={t("admin.webhooks.deliveryHistory")}
          error={deliveries.error}
        >
          <DataTable
            rows={deliveries.data ?? []}
            rowKey={(row) => row.id}
            columns={[
              { header: t("common.event"), render: (row) => row.event },
              { header: t("common.host"), render: (row) => row.endpoint_host },
              {
                header: t("common.result"),
                render: (row) =>
                  row.success ? (
                    <Badge variant="secondary">
                      {t("admin.webhooks.delivered")}
                    </Badge>
                  ) : (
                    <Badge variant="destructive">
                      {t("admin.webhooks.failed", {
                        status: row.status ?? "",
                      })}
                    </Badge>
                  ),
              },
              {
                header: t("common.error"),
                render: (row) => row.error ?? "",
              },
              {
                header: t("admin.webhooks.attempted"),
                render: (row) => row.attempted_at,
              },
            ]}
          />
        </Section>
      ) : null}
    </div>
  )
}
