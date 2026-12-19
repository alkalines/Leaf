import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Send, Shield, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createWebhook,
  deleteWebhook,
  testWebhook,
  type WebhookView,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { hasPermission } from "@/components/admin/permissions"
import { EmptyState, PageHeader } from "@/components/interface/primitives"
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
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import {
  fetchAllPages,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"

function splitEvents(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

function localPage<T extends object>(
  items: T[],
  request: PageRequest,
  label: (item: T) => string,
): Page<T> {
  const filtered = filterItems(items, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((item) => label(item).toLowerCase().includes(term))
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

/// Webhooks scoped to one server. Only administrators with the log permission
/// may manage them, because the webhook endpoints require it.
export function WebhooksPage({ serverId }: { serverId: string }) {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const allowed = account ? hasPermission(account, "log list") : false
  const [creating, setCreating] = useState(false)
  const [name, setName] = useState("")
  const [endpoint, setEndpoint] = useState("")
  const [events, setEvents] = useState("server:power.start")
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
          events: splitEvents(events),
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
      setEvents("server:power.start")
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
    () => [
      {
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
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
        id: "events",
        header: ({ column }) => (
          <DataGridColumnHeader title="Events" column={column} visibility />
        ),
        cell: ({ row }) => row.original.events.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  if (session.isPending) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Webhooks"
          description="Deliveries for events on this server."
        />
      </div>
    )
  }

  if (!allowed) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Webhooks"
          description="Deliveries for events on this server."
        />
        <EmptyState
          icon={Shield}
          title="Administrator access required"
          description="Only administrators with the log permission can manage server webhooks."
        />
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Webhooks"
        description="Deliveries for events on this server."
      />
      <ErrorAlert error={create.error ?? remove.error ?? test.error} />
      <ResourceTable
        title="Webhooks"
        description="Webhooks scoped to this server."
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

            return localPage(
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
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete webhook</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Deliveries to it stop immediately.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate(deleting.id)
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
