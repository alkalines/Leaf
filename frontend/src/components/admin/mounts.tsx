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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Switch } from "@/components/ui/switch"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction, useList } from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"
import { useSession } from "@/features/sessions/hooks"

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

/// One association list: the current members, their remove buttons, and the
/// field that adds another id.
function AssociationSection({
  title,
  emptyLabel,
  values,
  removing,
  onRemove,
  fieldId,
  fieldLabel,
  value,
  onValueChange,
  addLabel,
  adding,
  onAdd,
}: {
  title: string
  emptyLabel: string
  values: string[]
  removing: boolean
  onRemove: (value: string) => void
  fieldId: string
  fieldLabel: string
  value: string
  onValueChange: (value: string) => void
  addLabel: string
  adding: boolean
  onAdd: () => void
}) {
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{title}</h3>
      {values.length === 0 ? (
        <p className="text-sm text-muted-foreground">{emptyLabel}</p>
      ) : (
        <div className="flex flex-wrap gap-2">
          {values.map((item) => (
            <Button
              key={item}
              type="button"
              variant="outline"
              size="sm"
              disabled={removing}
              onClick={() => onRemove(item)}
            >
              {item}
              <X className="size-3" />
            </Button>
          ))}
        </div>
      )}
      <div className="flex items-end gap-2">
        <div className="flex-1">
          <Field
            id={fieldId}
            label={fieldLabel}
            value={value}
            onChange={onValueChange}
          />
        </div>
        <Button
          type="button"
          variant="outline"
          disabled={adding || value.trim() === ""}
          onClick={onAdd}
        >
          <Plus className="size-4" />
          {addLabel}
        </Button>
      </div>
    </div>
  )
}

/// Shared mounts, their paths, flags, and node, egg, and server associations.
export function MountsSection() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "mount create") : false
  const canUpdate = account ? hasPermission(account, "mount update") : false
  const canDelete = account ? hasPermission(account, "mount delete") : false

  const {
    open: creating,
    setOpen: setCreating,
    draft,
    setDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyMountDraft)
  const [associationsId, setAssociationsId] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<MountView | null>(null)
  const [nodeId, setNodeId] = useState("")
  const [eggId, setEggId] = useState("")
  const [serverId, setServerId] = useState("")

  const allMounts = useList(["admin", "mounts", "all"], () =>
    // server-paging: allowed — loads mount associations for the dialog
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
    () =>
      tableColumns<MountView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "paths",
          title: "Paths",
          cell: (row) => `${row.source} → ${row.target}`,
        },
        {
          id: "flags",
          title: "Flags",
          cell: (row) =>
            [
              row.read_only ? "read-only" : "read-write",
              row.user_mountable ? "user-mountable" : "admin-only",
            ].join(", "),
        },
        {
          id: "nodes",
          title: "Nodes",
          cell: (row) => row.nodes.join(", ") || "all",
        },
        {
          id: "eggs",
          title: "Eggs",
          cell: (row) => row.eggs.join(", ") || "all",
        },
        {
          id: "servers",
          title: "Servers",
          cell: (row) => row.servers.join(", ") || "none",
        },
      ]),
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
    <div className="flex flex-col gap-4">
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
                    openSheet()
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
              closeSheet()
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
            <AssociationSection
              title="Nodes"
              emptyLabel="All nodes."
              values={selected.nodes}
              removing={unassociateNode.isPending}
              onRemove={(value) => unassociateNode.mutate(value)}
              fieldId="mount-node-id"
              fieldLabel="Node id"
              value={nodeId}
              onValueChange={setNodeId}
              addLabel="Add node"
              adding={associateNode.isPending}
              onAdd={() => associateNode.mutate(undefined)}
            />
            <AssociationSection
              title="Eggs"
              emptyLabel="All eggs."
              values={selected.eggs}
              removing={unassociateEgg.isPending}
              onRemove={(value) => unassociateEgg.mutate(value)}
              fieldId="mount-egg-id"
              fieldLabel="Egg id"
              value={eggId}
              onValueChange={setEggId}
              addLabel="Add egg"
              adding={associateEgg.isPending}
              onAdd={() => associateEgg.mutate(undefined)}
            />
            <AssociationSection
              title="Servers"
              emptyLabel="No direct servers."
              values={selected.servers}
              removing={unassociateServer.isPending}
              onRemove={(value) => unassociateServer.mutate(value)}
              fieldId="mount-server-id"
              fieldLabel="Server id"
              value={serverId}
              onValueChange={setServerId}
              addLabel="Add server"
              adding={associateServer.isPending}
              onAdd={() => associateServer.mutate(undefined)}
            />
          </>
        ) : (
          <p className="text-sm text-muted-foreground">Loading mount.</p>
        )}
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete mount"
        description={
          <>
            Delete {deleting?.name}? Servers that use it lose the shared volume.
          </>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) {
            remove.mutate(deleting.id, {
              onSuccess: () => setDeleting(null),
            })
          }
        }}
      />
    </div>
  )
}
