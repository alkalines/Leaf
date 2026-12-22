import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { Pencil, Play, Plus, Trash2, Wrench } from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  type NodeView,
  registerNode,
  removeNode,
  type UpdateNode,
  updateNode,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { nodeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { formatAge } from "@/lib/time"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

type NodeDraft = {
  name: string
  hostname: string
  port: string
  location: string
}

const emptyDraft: NodeDraft = {
  name: "",
  hostname: "",
  port: "7171",
  location: "",
}

function draftFromNode(node: NodeView): NodeDraft {
  return {
    name: node.name,
    hostname: node.hostname,
    port: String(node.port),
    location: node.location,
  }
}

export function AdminNodesScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canCreate = account ? hasPermission(account, "node create") : false
  const canUpdate = account ? hasPermission(account, "node update") : false
  const canDelete = account ? hasPermission(account, "node delete") : false
  const {
    open: creating,
    setOpen: setCreating,
    draft,
    setDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyDraft)
  const [editing, setEditing] = useState<NodeView | null>(null)
  const [editDraft, setEditDraft] = useState<NodeDraft>(emptyDraft)
  const [deleting, setDeleting] = useState<NodeView | null>(null)

  const register = useMutation({
    mutationFn: async () => {
      await registerNode({
        body: {
          name: draft.name,
          hostname: draft.hostname,
          port: Number(draft.port),
          location: draft.location,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      closeSheet()
      toast.success("Node registered.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const edit = useMutation({
    mutationFn: async (input: { id: string; draft: NodeDraft }) => {
      await updateNode({
        path: { id: input.id },
        body: {
          name: input.draft.name,
          hostname: input.draft.hostname,
          port: Number(input.draft.port),
          location: input.draft.location,
        } as UpdateNode,
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setEditing(null)
      toast.success("Node updated.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const setStatus = useMutation({
    mutationFn: async (input: { id: string; status: string }) => {
      await updateNode({
        path: { id: input.id },
        body: { status: input.status } as UpdateNode,
        throwOnError: true,
      })
    },
    onSuccess: () => {
      toast.success("Node status updated.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeNode({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeleting(null)
      toast.success("Node removed.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const failure =
    register.error ?? edit.error ?? setStatus.error ?? remove.error

  const columns = useMemo<ColumnDef<DataGridFeatures, NodeView>[]>(
    () =>
      tableColumns<NodeView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => (
            <Link
              to="/admin/nodes/$nodeId"
              params={{ nodeId: row.id }}
              className="font-medium hover:underline"
            >
              {row.name}
            </Link>
          ),
          primary: true,
          sorting: true,
        },
        {
          id: "address",
          title: "Address",
          cell: (row) => `${row.hostname}:${row.port}`,
        },
        {
          id: "location",
          title: "Location",
          cell: (row) => row.location,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => (
            <StatusBadge tone={nodeStatusTone(row.status)}>
              {row.status}
            </StatusBadge>
          ),
        },
        {
          id: "last_seen",
          title: "Last seen",
          cell: (row) => (
            <span className="text-muted-foreground">
              {formatAge(row.last_seen)}
            </span>
          ),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader title="Nodes" description="Agents that host servers." />
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Node inventory"
        description="Every agent registered with the panel."
        columns={columns}
        getRowId={(node) => node.id}
        getRowLabel={(node) => node.name}
        queryKey={keys.nodes}
        query={(request) => fetchPage<NodeView>("/api/v1/nodes", request)}
        searchPlaceholder="Search nodes…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "hostname", label: "Address", type: "text" },
          { key: "port", label: "Port", type: "text" },
          { key: "location", label: "Location", type: "text" },
          { key: "status", label: "Status", type: "text" },
          { key: "last_seen", label: "Last seen", type: "text" },
        ]}
        refetchInterval={(page) =>
          (page?.data ?? []).some((node) => node.status !== "online")
            ? 1_000
            : false
        }
        rowActions={(node) => {
          const actions: RowAction[] = []
          if (canUpdate) {
            actions.push({
              label: node.status === "maintenance" ? "Resume" : "Maintenance",
              icon: node.status === "maintenance" ? Play : Wrench,
              disabled: setStatus.isPending,
              onSelect: () => {
                setStatus.mutate({
                  id: node.id,
                  status:
                    node.status === "maintenance" ? "online" : "maintenance",
                })
              },
            })
            actions.push({
              label: "Edit",
              icon: Pencil,
              onSelect: () => {
                setEditing(node)
                setEditDraft(draftFromNode(node))
              },
            })
          }
          if (canDelete) {
            actions.push({
              label: "Remove",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(node),
            })
          }
          return actions
        }}
        actions={
          canCreate
            ? [
                {
                  label: "Add node",
                  icon: Plus,
                  onClick: () => {
                    openSheet()
                  },
                },
              ]
            : undefined
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add node"
        description="Register an agent with the panel."
        submitLabel="Register"
        pending={register.isPending}
        error={register.error}
        onSubmit={() => register.mutate()}
      >
        <NodeFields idPrefix="create-node" draft={draft} onChange={setDraft} />
      </FormSheet>

      <FormSheet
        open={editing !== null}
        onOpenChange={(open) => {
          if (!open) {
            setEditing(null)
          }
        }}
        title="Edit node"
        description="Change the address and label the panel uses for this node."
        submitLabel="Save"
        pending={edit.isPending}
        error={edit.error}
        onSubmit={() => {
          if (editing) {
            edit.mutate({ id: editing.id, draft: editDraft })
          }
        }}
      >
        <NodeFields
          idPrefix="edit-node"
          draft={editDraft}
          onChange={setEditDraft}
        />
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Remove node"
        description={
          <>Remove {deleting?.name}? Servers on it keep their configuration.</>
        }
        confirmLabel="Remove"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) remove.mutate(deleting.id)
        }}
      />
    </div>
  )
}

function NodeFields({
  idPrefix,
  draft,
  onChange,
}: {
  idPrefix: string
  draft: NodeDraft
  onChange: (draft: NodeDraft) => void
}) {
  return (
    <>
      <Field id={`${idPrefix}-name`} label="Name">
        <Input
          id={`${idPrefix}-name`}
          required
          value={draft.name}
          onChange={(event) => onChange({ ...draft, name: event.target.value })}
        />
      </Field>
      <Field id={`${idPrefix}-hostname`} label="Hostname">
        <Input
          id={`${idPrefix}-hostname`}
          required
          value={draft.hostname}
          onChange={(event) =>
            onChange({ ...draft, hostname: event.target.value })
          }
        />
      </Field>
      <Field id={`${idPrefix}-port`} label="Port">
        <Input
          id={`${idPrefix}-port`}
          type="number"
          required
          value={draft.port}
          onChange={(event) => onChange({ ...draft, port: event.target.value })}
        />
      </Field>
      <Field id={`${idPrefix}-location`} label="Location">
        <Input
          id={`${idPrefix}-location`}
          required
          value={draft.location}
          onChange={(event) =>
            onChange({ ...draft, location: event.target.value })
          }
        />
      </Field>
    </>
  )
}
