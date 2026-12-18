import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import { type NodeView, registerNode, removeNode, updateNode } from "@/client"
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
import { Badge, nodeStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { formatAge } from "@/lib/time"
import { AdminPageHeader, ErrorAlert } from "./common"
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
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<NodeDraft>(emptyDraft)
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
      setCreating(false)
      setDraft(emptyDraft)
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
        },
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
        body: { status: input.status },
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
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => `${row.original.hostname}:${row.original.port}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "location",
        header: ({ column }) => (
          <DataGridColumnHeader title="Location" column={column} visibility />
        ),
        cell: ({ row }) => row.original.location,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={nodeStatusTone(row.original.status)}>
            {row.original.status}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "last_seen",
        header: ({ column }) => (
          <DataGridColumnHeader title="Last seen" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="text-muted-foreground">
            {formatAge(row.original.last_seen)}
          </span>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.name}
            actions={[
              ...(canUpdate
                ? [
                    {
                      label:
                        row.original.status === "maintenance"
                          ? "Resume"
                          : "Maintenance",
                      disabled: setStatus.isPending,
                      onSelect: () => {
                        setStatus.mutate({
                          id: row.original.id,
                          status:
                            row.original.status === "maintenance"
                              ? "online"
                              : "maintenance",
                        })
                      },
                    },
                    {
                      label: "Edit",
                      onSelect: () => {
                        setEditing(row.original)
                        setEditDraft(draftFromNode(row.original))
                      },
                    },
                  ]
                : []),
              ...(canDelete
                ? [
                    {
                      label: "Remove",
                      destructive: true,
                      onSelect: () => {
                        setDeleting(row.original)
                      },
                    },
                  ]
                : []),
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [canUpdate, canDelete, setStatus.isPending, setStatus.mutate],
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
        queryKey={keys.nodes}
        query={(request) => fetchPage<NodeView>("/api/v1/nodes", request)}
        searchPlaceholder="Search nodes…"
        refetchInterval={(page) =>
          (page?.data ?? []).some((node) => node.status !== "online")
            ? 1_000
            : false
        }
        actions={
          canCreate ? (
            <Button
              onClick={() => {
                setDraft(emptyDraft)
                setCreating(true)
              }}
            >
              Add node
            </Button>
          ) : null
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

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove node</AlertDialogTitle>
            <AlertDialogDescription>
              Remove {deleting?.name}? Servers on it keep their configuration.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) remove.mutate(deleting.id)
              }}
            >
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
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
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-name`}>Name</Label>
        <Input
          id={`${idPrefix}-name`}
          required
          value={draft.name}
          onChange={(event) => onChange({ ...draft, name: event.target.value })}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-hostname`}>Hostname</Label>
        <Input
          id={`${idPrefix}-hostname`}
          required
          value={draft.hostname}
          onChange={(event) =>
            onChange({ ...draft, hostname: event.target.value })
          }
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-port`}>Port</Label>
        <Input
          id={`${idPrefix}-port`}
          type="number"
          required
          value={draft.port}
          onChange={(event) => onChange({ ...draft, port: event.target.value })}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-location`}>Location</Label>
        <Input
          id={`${idPrefix}-location`}
          required
          value={draft.location}
          onChange={(event) =>
            onChange({ ...draft, location: event.target.value })
          }
        />
      </div>
    </>
  )
}
