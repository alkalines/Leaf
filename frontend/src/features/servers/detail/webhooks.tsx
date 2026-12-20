import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Send, Trash2 } from "lucide-react"
import { type ReactNode, useMemo, useState } from "react"
import {
  createWebhook,
  deleteWebhook,
  testWebhook,
  type WebhookView,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { clientPage, fetchAllPages } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { toApiError } from "@/lib/api"

/// The Notifications card in Server Settings: server-scoped webhook deliveries
/// in one ResourceTable. The caller must hold the administrator `log list`
/// permission, which the settings page checks before rendering the card. A
/// placeholder keeps the card header visible over blurred, inert rows.
export function ServerWebhooksCard({
  serverId,
  placeholder,
}: {
  serverId: string
  placeholder?: ReactNode
}) {
  const queryClient = useQueryClient()
  const [creating, setCreating] = useState(false)
  const [name, setName] = useState("")
  const [endpoint, setEndpoint] = useState("")
  const [events, setEvents] = useState<string[]>(["server:power.start"])
  const [secret, setSecret] = useState("")
  const [deleting, setDeleting] = useState<WebhookView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "webhooks"],
    })
  }

  const create = useMutation({
    mutationFn: async () => {
      await createWebhook({
        body: {
          name,
          endpoint,
          events,
          secret,
          scope: "server",
          server_id: serverId,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setName("")
      setEndpoint("")
      setEvents(["server:power.start"])
      setSecret("")
      invalidate()
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await deleteWebhook({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeleting(null)
      invalidate()
    },
  })

  const test = useMutation({
    mutationFn: async (id: string) => {
      await testWebhook({ path: { id }, throwOnError: true })
    },
    onSuccess: invalidate,
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, WebhookView>[]>(
    () =>
      tableColumns<WebhookView>([
        {
          id: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
        },
        {
          id: "endpoint",
          title: "Endpoint",
          cell: (row) => row.endpoint,
        },
        {
          id: "events",
          title: "Events",
          cell: (row) => row.events.join(", "),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={create.error ?? remove.error ?? test.error} />
      <ResourceTable
        title="Notifications"
        description="Deliver notifications for this server through webhooks."
        placeholder={placeholder}
        columns={columns}
        getRowId={(webhook) => webhook.id}
        getRowLabel={(webhook) => webhook.name}
        queryKey={["server", serverId, "webhooks"]}
        query={async (request) => {
          try {
            const all = await fetchAllPages<WebhookView>("/api/v1/webhooks", {
              perPage: 200,
              filters: { scope: "server" },
            })
            const scoped = all.filter(
              (webhook) =>
                webhook.scope === "server" && webhook.server_id === serverId,
            )

            return clientPage(
              scoped,
              request,
              (webhook) =>
                `${webhook.name} ${webhook.endpoint} ${webhook.events.join(" ")}`,
            )
          } catch (error) {
            throw toApiError(error)
          }
        }}
        searchPlaceholder="Search webhooks…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "endpoint", label: "Endpoint", type: "text" },
          { key: "events", label: "Events", type: "text" },
        ]}
        empty="No webhooks for this server."
        actions={[
          {
            label: "Create webhook",
            icon: Plus,
            disabled: create.isPending,
            onClick: () => setCreating(true),
          },
        ]}
        rowActions={(webhook) => {
          const actions: RowAction[] = [
            {
              label: "Test",
              icon: Send,
              disabled: test.isPending,
              onSelect: () => test.mutate(webhook.id),
            },
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: remove.isPending,
              onSelect: () => setDeleting(webhook),
            },
          ]
          return actions
        }}
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create webhook"
        description="Deliver events from this server to an endpoint."
        submitLabel="Create webhook"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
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
        <MultiValueInput
          id="server-webhook-events"
          label="Events"
          value={events}
          onChange={setEvents}
          placeholder="Add event…"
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
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
          }
        }}
        title="Delete webhook"
        description={
          <>Delete {deleting?.name}? Deliveries to it stop immediately.</>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) {
            remove.mutate(deleting.id)
          }
        }}
      />
    </div>
  )
}
