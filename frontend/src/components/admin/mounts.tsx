import type { ColumnDef } from "@tanstack/react-table"
import { Link2, Lock, Plus, Trash2, Unlock, X } from "lucide-react"
import { useMemo, useState } from "react"
import {
  addMountEgg,
  addMountNode,
  addMountServer,
  createMount,
  deleteMount,
  type MountView,
  removeMountEgg,
  removeMountNode,
  removeMountServer,
  updateMount,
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
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Switch } from "@/components/ui/switch"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction, useList } from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"

type MountDraft = {
  name: string
  description: string
  source: string
  target: string
  readOnly: boolean
  userMountable: boolean
}

const emptyMountDraft: MountDraft = {
  name: "",
  description: "",
  source: "",
  target: "",
  readOnly: false,
  userMountable: false,
}

/// Shared mounts, their paths, flags, and node, egg, and server associations.
export function MountsScreen() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "mount create") : false
  const canUpdate = account ? hasPermission(account, "mount update") : false
  const canDelete = account ? hasPermission(account, "mount delete") : false

  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<MountDraft>(emptyMountDraft)
  const [associationsId, setAssociationsId] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<MountView | null>(null)
  const [nodeId, setNodeId] = useState("")
  const [eggId, setEggId] = useState("")
  const [serverId, setServerId] = useState("")

  const allMounts = useList(["admin", "mounts", "all"], () =>
    fetchAllPages<MountView>("/api/v1/mounts", { perPage: 200 }),
  )
  const selected =
    associationsId === null
      ? null
      : ((allMounts.data ?? []).find((mount) => mount.id === associationsId) ??
        null)

  const invalidate = [["admin", "mounts"]]
  const create = useAction(async (input: MountDraft) => {
    await createMount({
      body: {
        name: input.name,
        description: input.description.trim() === "" ? null : input.description,
        source: input.source,
        target: input.target,
        read_only: input.readOnly,
        user_mountable: input.userMountable,
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteMount({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const toggleReadOnly = useAction(
    (mount: MountView) =>
      updateMount({
        path: { id: mount.id },
        body: {
          name: mount.name,
          description: mount.description ?? null,
          source: mount.source,
          target: mount.target,
          read_only: !mount.read_only,
          user_mountable: mount.user_mountable,
        },
        throwOnError: true,
      }),
    invalidate,
  )
  const associateNode = useAction(async () => {
    if (associationsId === null) {
      return
    }
    await addMountNode({
      path: { id: associationsId },
      body: { node_id: nodeId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const unassociateNode = useAction((nodeValue: string) => {
    if (associationsId === null) {
      return Promise.resolve()
    }
    return removeMountNode({
      path: { id: associationsId, node_id: nodeValue },
      throwOnError: true,
    })
  }, invalidate)
  const associateEgg = useAction(async () => {
    if (associationsId === null) {
      return
    }
    await addMountEgg({
      path: { id: associationsId },
      body: { egg_id: eggId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const unassociateEgg = useAction((eggValue: string) => {
    if (associationsId === null) {
      return Promise.resolve()
    }
    return removeMountEgg({
      path: { id: associationsId, egg_id: eggValue },
      throwOnError: true,
    })
  }, invalidate)
  const associateServer = useAction(async () => {
    if (associationsId === null) {
      return
    }
    await addMountServer({
      path: { id: associationsId },
      body: { server_id: serverId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const unassociateServer = useAction((serverValue: string) => {
    if (associationsId === null) {
      return Promise.resolve()
    }
    return removeMountServer({
      path: { id: associationsId, server_id: serverValue },
      throwOnError: true,
    })
  }, invalidate)

  const columns = useMemo<ColumnDef<DataGridFeatures, MountView>[]>(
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
        id: "paths",
        header: ({ column }) => (
          <DataGridColumnHeader title="Paths" column={column} visibility />
        ),
        cell: ({ row }) => `${row.original.source} → ${row.original.target}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "flags",
        header: ({ column }) => (
          <DataGridColumnHeader title="Flags" column={column} visibility />
        ),
        cell: ({ row }) =>
          [
            row.original.read_only ? "read-only" : "read-write",
            row.original.user_mountable ? "user-mountable" : "admin-only",
          ].join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "nodes",
        header: ({ column }) => (
          <DataGridColumnHeader title="Nodes" column={column} visibility />
        ),
        cell: ({ row }) => row.original.nodes.join(", ") || "all",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "eggs",
        header: ({ column }) => (
          <DataGridColumnHeader title="Eggs" column={column} visibility />
        ),
        cell: ({ row }) => row.original.eggs.join(", ") || "all",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "servers",
        header: ({ column }) => (
          <DataGridColumnHeader title="Servers" column={column} visibility />
        ),
        cell: ({ row }) => row.original.servers.join(", ") || "none",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const associationFailure =
    associateNode.error ??
    unassociateNode.error ??
    associateEgg.error ??
    unassociateEgg.error ??
    associateServer.error ??
    unassociateServer.error

  const failure = create.error ?? remove.error ?? toggleReadOnly.error

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Mounts"
        description="Shared volumes attached to nodes, eggs, and servers."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Mounts"
        columns={columns}
        getRowId={(mount) => mount.id}
        getRowLabel={(mount) => mount.name}
        queryKey={["admin", "mounts"]}
        query={(request) => fetchPage<MountView>("/api/v1/mounts", request)}
        searchPlaceholder="Search mounts…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "source", label: "Source", type: "text" },
          { key: "target", label: "Target", type: "text" },
        ]}
        actions={
          canCreate
            ? [
                {
                  label: "Create mount",
                  icon: Plus,
                  onClick: () => {
                    setDraft(emptyMountDraft)
                    setCreating(true)
                  },
                },
              ]
            : []
        }
        rowActions={(mount) => {
          const actions: RowAction[] = [
            {
              label: "Associations",
              icon: Link2,
              onSelect: () => setAssociationsId(mount.id),
            },
          ]
          if (canUpdate) {
            actions.push({
              label: mount.read_only ? "Make writable" : "Make read-only",
              icon: mount.read_only ? Unlock : Lock,
              disabled: toggleReadOnly.isPending,
              onSelect: () => toggleReadOnly.mutate(mount),
            })
          }
          if (canDelete) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(mount),
            })
          }
          return actions
        }}
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create mount"
        description="Share a volume with nodes, eggs, or servers."
        submitLabel="Create mount"
        pending={create.isPending}
        error={create.error}
        onSubmit={() =>
          create.mutate(draft, {
            onSuccess: () => {
              setCreating(false)
              setDraft(emptyMountDraft)
            },
          })
        }
      >
        <Field
          id="mount-name"
          label="Name"
          value={draft.name}
          onChange={(name) => setDraft({ ...draft, name })}
          required
        />
        <Field
          id="mount-description"
          label="Description"
          value={draft.description}
          onChange={(description) => setDraft({ ...draft, description })}
        />
        <Field
          id="mount-source"
          label="Source path"
          value={draft.source}
          onChange={(source) => setDraft({ ...draft, source })}
          required
        />
        <Field
          id="mount-target"
          label="Target path"
          value={draft.target}
          onChange={(target) => setDraft({ ...draft, target })}
          required
        />
        <div className="flex items-center justify-between gap-3">
          <Label htmlFor="mount-read-only">Read-only</Label>
          <Switch
            id="mount-read-only"
            checked={draft.readOnly}
            onCheckedChange={(readOnly) => setDraft({ ...draft, readOnly })}
          />
        </div>
        <div className="flex items-center justify-between gap-3">
          <Label htmlFor="mount-user-mountable">User-mountable</Label>
          <Switch
            id="mount-user-mountable"
            checked={draft.userMountable}
            onCheckedChange={(userMountable) =>
              setDraft({ ...draft, userMountable })
            }
          />
        </div>
      </FormSheet>

      <FormSheet
        open={associationsId !== null}
        onOpenChange={(open) => !open && setAssociationsId(null)}
        title={`Associations for ${selected?.name ?? "mount"}`}
        description="Associate the mount with nodes, eggs, or servers."
        submitLabel="Done"
        onSubmit={() => setAssociationsId(null)}
      >
        <ErrorAlert error={associationFailure} />
        {selected ? (
          <>
            <div className="flex flex-col gap-2">
              <h3 className="text-sm font-medium">Nodes</h3>
              {selected.nodes.length === 0 ? (
                <p className="text-sm text-muted-foreground">All nodes.</p>
              ) : (
                <div className="flex flex-wrap gap-2">
                  {selected.nodes.map((value) => (
                    <Button
                      key={value}
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={unassociateNode.isPending}
                      onClick={() => unassociateNode.mutate(value)}
                    >
                      {value}
                      <X className="size-3" />
                    </Button>
                  ))}
                </div>
              )}
              <div className="flex items-end gap-2">
                <div className="flex-1">
                  <Field
                    id="mount-node-id"
                    label="Node id"
                    value={nodeId}
                    onChange={setNodeId}
                  />
                </div>
                <Button
                  type="button"
                  variant="outline"
                  disabled={associateNode.isPending || nodeId.trim() === ""}
                  onClick={() => associateNode.mutate(undefined)}
                >
                  <Plus className="size-4" />
                  Add node
                </Button>
              </div>
            </div>
            <div className="flex flex-col gap-2">
              <h3 className="text-sm font-medium">Eggs</h3>
              {selected.eggs.length === 0 ? (
                <p className="text-sm text-muted-foreground">All eggs.</p>
              ) : (
                <div className="flex flex-wrap gap-2">
                  {selected.eggs.map((value) => (
                    <Button
                      key={value}
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={unassociateEgg.isPending}
                      onClick={() => unassociateEgg.mutate(value)}
                    >
                      {value}
                      <X className="size-3" />
                    </Button>
                  ))}
                </div>
              )}
              <div className="flex items-end gap-2">
                <div className="flex-1">
                  <Field
                    id="mount-egg-id"
                    label="Egg id"
                    value={eggId}
                    onChange={setEggId}
                  />
                </div>
                <Button
                  type="button"
                  variant="outline"
                  disabled={associateEgg.isPending || eggId.trim() === ""}
                  onClick={() => associateEgg.mutate(undefined)}
                >
                  <Plus className="size-4" />
                  Add egg
                </Button>
              </div>
            </div>
            <div className="flex flex-col gap-2">
              <h3 className="text-sm font-medium">Servers</h3>
              {selected.servers.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  No direct servers.
                </p>
              ) : (
                <div className="flex flex-wrap gap-2">
                  {selected.servers.map((value) => (
                    <Button
                      key={value}
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={unassociateServer.isPending}
                      onClick={() => unassociateServer.mutate(value)}
                    >
                      {value}
                      <X className="size-3" />
                    </Button>
                  ))}
                </div>
              )}
              <div className="flex items-end gap-2">
                <div className="flex-1">
                  <Field
                    id="mount-server-id"
                    label="Server id"
                    value={serverId}
                    onChange={setServerId}
                  />
                </div>
                <Button
                  type="button"
                  variant="outline"
                  disabled={associateServer.isPending || serverId.trim() === ""}
                  onClick={() => associateServer.mutate(undefined)}
                >
                  <Plus className="size-4" />
                  Add server
                </Button>
              </div>
            </div>
          </>
        ) : (
          <p className="text-sm text-muted-foreground">Loading mount.</p>
        )}
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete mount</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Servers that use it lose the shared
              volume.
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
