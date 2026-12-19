import type { ColumnDef } from "@tanstack/react-table"
import {
  Copy,
  FlaskConical,
  List,
  Plus,
  RotateCcw,
  Trash2,
  X,
} from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  createWebhook,
  type DeliveryView,
  deleteWebhook,
  type EventView,
  replicateWebhook,
  restoreWebhook,
  testWebhook,
  type WebhookTypeView,
  type WebhookView,
} from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
  useList,
} from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { AdminPageHeader, ErrorAlert } from "./common"

type WebhookDraft = {
  name: string
  description: string
  endpoint: string
  scope: string
  serverId: string
  type: string
  events: string
  secret: string
  payloadTemplate: string
  headers: string
}

const emptyWebhookDraft: WebhookDraft = {
  name: "",
  description: "",
  endpoint: "",
  scope: "global",
  serverId: "",
  type: "generic",
  events: "",
  secret: "",
  payloadTemplate: "",
  headers: "",
}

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
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<WebhookDraft>(emptyWebhookDraft)
  const [selected, setSelected] = useState<WebhookView | null>(null)
  const [deleting, setDeleting] = useState<WebhookView | null>(null)

  const types = useList(
    ["admin", "webhook-types"],
    () =>
      fetchAllPages<WebhookTypeView>("/api/v1/webhooks/types", {
        perPage: 200,
      }),
    creating,
  )
  const catalogEvents = useList(
    ["admin", "webhook-events", draft.scope],
    () =>
      fetchAllPages<EventView>("/api/v1/webhooks/events", {
        perPage: 200,
        filters: { scope: draft.scope },
      }),
    creating,
  )

  const invalidate = [["admin", "webhooks"]]
  const create = useAction(async (input: WebhookDraft) => {
    await createWebhook({
      body: {
        name: input.name,
        description: input.description.trim() === "" ? null : input.description,
        endpoint: input.endpoint,
        events: splitEvents(input.events),
        type: input.type,
        payload_template:
          input.payloadTemplate.trim() === "" ? null : input.payloadTemplate,
        headers: parseHeaders(input.headers),
        secret: input.secret,
        scope: input.scope,
        server_id: input.scope === "server" ? input.serverId.trim() : null,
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
  const replicate = useAction(async (id: string) => {
    const { data } = await replicateWebhook({
      path: { id },
      throwOnError: true,
    })
    toast.success(`Replicated as ${data.name}.`)
  }, invalidate)
  const test = useAction(async (id: string) => {
    await testWebhook({ path: { id }, throwOnError: true })
    toast.success("Test delivery queued.")
  }, invalidate)

  const columns = useMemo<ColumnDef<DataGridFeatures, WebhookView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "endpoint",
        id: "endpoint",
        header: ({ column }) => (
          <DataGridColumnHeader title="Endpoint" column={column} visibility />
        ),
        cell: ({ row }) => row.original.endpoint,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "scope",
        id: "scope",
        header: ({ column }) => (
          <DataGridColumnHeader title="Scope" column={column} visibility />
        ),
        cell: ({ row }) => row.original.scope,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "type",
        header: ({ column }) => (
          <DataGridColumnHeader title="Type" column={column} visibility />
        ),
        cell: ({ row }) => row.original.type,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "events",
        header: ({ column }) => (
          <DataGridColumnHeader title="Events" column={column} visibility />
        ),
        cell: ({ row }) => row.original.events.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "state",
        header: ({ column }) => (
          <DataGridColumnHeader title="State" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.deleted ? (
            <Badge variant="destructive">deleted</Badge>
          ) : (
            <Badge variant="outline">active</Badge>
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const deliveryColumns = useMemo<ColumnDef<DataGridFeatures, DeliveryView>[]>(
    () => [
      {
        accessorKey: "event",
        id: "event",
        header: ({ column }) => (
          <DataGridColumnHeader title="Event" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.event}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "endpoint_host",
        id: "endpoint_host",
        header: ({ column }) => (
          <DataGridColumnHeader title="Host" column={column} visibility />
        ),
        cell: ({ row }) => row.original.endpoint_host,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "result",
        header: ({ column }) => (
          <DataGridColumnHeader title="Result" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.success ? (
            <Badge variant="outline">delivered</Badge>
          ) : (
            <Badge variant="destructive">
              failed {row.original.status ?? ""}
            </Badge>
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "error",
        header: ({ column }) => (
          <DataGridColumnHeader title="Error" column={column} visibility />
        ),
        cell: ({ row }) => row.original.error ?? "",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "attempted_at",
        id: "attempted_at",
        header: ({ column }) => (
          <DataGridColumnHeader title="Attempted" column={column} visibility />
        ),
        cell: ({ row }) => row.original.attempted_at,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const failure = remove.error ?? restore.error ?? replicate.error ?? test.error

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Webhooks"
        description="Outbound webhook configurations, event catalogs, test deliveries, and delivery history."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Webhooks"
        columns={columns}
        getRowId={(webhook) => webhook.id}
        getRowLabel={(webhook) => webhook.name}
        queryKey={["admin", "webhooks"]}
        query={(request) =>
          fetchPage<WebhookView>("/api/v1/webhooks", {
            ...request,
            filters: { include_deleted: "true" },
          })
        }
        searchPlaceholder="Search webhooks…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "endpoint", label: "Endpoint", type: "text" },
          {
            key: "scope",
            label: "Scope",
            type: "select",
            options: [
              { value: "global", label: "Global" },
              { value: "server", label: "Server" },
            ],
          },
        ]}
        actions={[
          {
            label: "Create webhook",
            icon: Plus,
            onClick: () => {
              setDraft(emptyWebhookDraft)
              setCreating(true)
            },
          },
        ]}
        rowActions={(webhook) => {
          const actions: RowAction[] = [
            {
              label: "Deliveries",
              icon: List,
              onSelect: () => setSelected(webhook),
            },
            {
              label: "Test",
              icon: FlaskConical,
              disabled: test.isPending,
              onSelect: () => test.mutate(webhook.id),
            },
            {
              label: "Replicate",
              icon: Copy,
              disabled: replicate.isPending,
              onSelect: () => replicate.mutate(webhook.id),
            },
          ]
          if (webhook.deleted) {
            actions.push({
              label: "Restore",
              icon: RotateCcw,
              disabled: restore.isPending,
              onSelect: () => restore.mutate(webhook.id),
            })
          } else {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(webhook),
            })
          }
          return actions
        }}
      />

      {selected ? (
        <ResourceTable
          title={`Delivery history — ${selected.name}`}
          columns={deliveryColumns}
          getRowId={(delivery) => delivery.id}
          getRowLabel={(delivery) => delivery.event}
          queryKey={["admin", "webhooks", selected.id, "deliveries"]}
          query={(request) =>
            fetchPage<DeliveryView>(
              `/api/v1/webhooks/${selected.id}/deliveries`,
              request,
            )
          }
          searchPlaceholder="Search deliveries…"
          filters={[
            { key: "event", label: "Event", type: "text" },
            {
              key: "success",
              label: "Success",
              type: "boolean",
            },
          ]}
          actions={[
            {
              label: "Close",
              icon: X,
              onClick: () => setSelected(null),
            },
          ]}
          showRowActions={false}
        />
      ) : null}

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create webhook"
        description="Send outbound event deliveries to an endpoint."
        submitLabel="Create webhook"
        pending={create.isPending}
        error={create.error ?? types.error ?? catalogEvents.error}
        onSubmit={() =>
          create.mutate(draft, {
            onSuccess: () => {
              setCreating(false)
              setDraft(emptyWebhookDraft)
            },
          })
        }
      >
        <Field
          id="webhook-name"
          label="Name"
          value={draft.name}
          onChange={(name) => setDraft({ ...draft, name })}
          required
        />
        <Field
          id="webhook-description"
          label="Description"
          value={draft.description}
          onChange={(description) => setDraft({ ...draft, description })}
        />
        <Field
          id="webhook-endpoint"
          label="Endpoint URL"
          value={draft.endpoint}
          onChange={(endpoint) => setDraft({ ...draft, endpoint })}
          required
        />
        <Field
          id="webhook-events"
          label="Events (comma-separated)"
          value={draft.events}
          onChange={(events) => setDraft({ ...draft, events })}
          required
        />
        <Field
          id="webhook-secret"
          label="Signing secret"
          type="password"
          value={draft.secret}
          onChange={(secret) => setDraft({ ...draft, secret })}
          required
        />
        <Field
          id="webhook-server"
          label="Server id (for server scope)"
          value={draft.serverId}
          onChange={(serverId) => setDraft({ ...draft, serverId })}
        />
        <Field
          id="webhook-payload"
          label="Payload template"
          value={draft.payloadTemplate}
          onChange={(payloadTemplate) =>
            setDraft({ ...draft, payloadTemplate })
          }
        />
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="webhook-scope">Scope</Label>
          <SelectInput
            id="webhook-scope"
            value={draft.scope}
            onChange={(scope) => setDraft({ ...draft, scope })}
          >
            <SelectOption value="global">Global</SelectOption>
            <SelectOption value="server">Server</SelectOption>
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="webhook-type">Type</Label>
          <SelectInput
            id="webhook-type"
            value={draft.type}
            onChange={(type) => setDraft({ ...draft, type })}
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="webhook-headers">
            Headers (one Key: Value per line)
          </Label>
          <Textarea
            id="webhook-headers"
            rows={4}
            value={draft.headers}
            onChange={(event) =>
              setDraft({ ...draft, headers: event.target.value })
            }
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Catalog events:{" "}
          {(catalogEvents.data ?? [])
            .map((event) => `${event.name} (${event.label})`)
            .join(", ") || "none"}
        </p>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete webhook</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? It can be restored from the deleted
              webhooks list.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate(deleting.id, {
                    onSuccess: () => setDeleting(null),
                  })
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
