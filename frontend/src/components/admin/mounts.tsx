import { useState } from "react"
import {
  addMountEgg,
  addMountNode,
  addMountServer,
  createMount,
  deleteMount,
  listMounts,
  type MountView,
  removeMountEgg,
  removeMountNode,
  removeMountServer,
  updateMount,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

/// Shared mounts, their paths, flags, and node, egg, and server associations.
export function MountsScreen() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "mount create") : false
  const canUpdate = account ? hasPermission(account, "mount update") : false
  const canDelete = account ? hasPermission(account, "mount delete") : false

  const [name, setName] = useText()
  const [description, setDescription] = useText()
  const [source, setSource] = useText()
  const [target, setTarget] = useText()
  const [readOnly, setReadOnly] = useState(false)
  const [userMountable, setUserMountable] = useState(false)
  const [selectedMountId, setSelectedMountId] = useState<string | null>(null)
  const [nodeId, setNodeId] = useText()
  const [eggId, setEggId] = useText()
  const [serverId, setServerId] = useText()
  const mounts = useList(["admin", "mounts"], async () => {
    const { data } = await listMounts({
      query: { page: 1, per_page: 100 },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const selected = (mounts.data ?? []).find(
    (mount) => mount.id === selectedMountId,
  )

  const invalidate = [["admin", "mounts"]]
  const create = useAction(async () => {
    await createMount({
      body: {
        name,
        description: description.trim() === "" ? null : description,
        source,
        target,
        read_only: readOnly,
        user_mountable: userMountable,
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
    if (selectedMountId === null) {
      return
    }
    await addMountNode({
      path: { id: selectedMountId },
      body: { node_id: nodeId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const unassociateNode = useAction((nodeValue: string) => {
    if (selectedMountId === null) {
      return Promise.resolve()
    }
    return removeMountNode({
      path: { id: selectedMountId, node_id: nodeValue },
      throwOnError: true,
    })
  }, invalidate)
  const associateEgg = useAction(async () => {
    if (selectedMountId === null) {
      return
    }
    await addMountEgg({
      path: { id: selectedMountId },
      body: { egg_id: eggId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const unassociateEgg = useAction((eggValue: string) => {
    if (selectedMountId === null) {
      return Promise.resolve()
    }
    return removeMountEgg({
      path: { id: selectedMountId, egg_id: eggValue },
      throwOnError: true,
    })
  }, invalidate)
  const associateServer = useAction(async () => {
    if (selectedMountId === null) {
      return
    }
    await addMountServer({
      path: { id: selectedMountId },
      body: { server_id: serverId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const unassociateServer = useAction((serverValue: string) => {
    if (selectedMountId === null) {
      return Promise.resolve()
    }
    return removeMountServer({
      path: { id: selectedMountId, server_id: serverValue },
      throwOnError: true,
    })
  }, invalidate)

  const failure =
    mounts.error ??
    create.error ??
    remove.error ??
    toggleReadOnly.error ??
    associateNode.error ??
    unassociateNode.error ??
    associateEgg.error ??
    unassociateEgg.error ??
    associateServer.error ??
    unassociateServer.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Mounts"
        description="Shared volumes attached to nodes, eggs, and servers."
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {canCreate ? (
        <Section title="Create mount" error={create.error}>
          <FormRow
            submit="Create mount"
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <Field
              id="mount-name"
              label="Name"
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="mount-description"
              label="Description"
              value={description}
              onChange={setDescription}
            />
            <Field
              id="mount-source"
              label="Source path"
              value={source}
              onChange={setSource}
              required
            />
            <Field
              id="mount-target"
              label="Target path"
              value={target}
              onChange={setTarget}
              required
            />
          </FormRow>
          <div className="flex flex-wrap gap-6">
            <label
              htmlFor="mount-read-only"
              className="flex items-center gap-2 text-sm"
            >
              <Switch
                id="mount-read-only"
                checked={readOnly}
                onCheckedChange={setReadOnly}
              />
              Read-only
            </label>
            <label
              htmlFor="mount-user-mountable"
              className="flex items-center gap-2 text-sm"
            >
              <Switch
                id="mount-user-mountable"
                checked={userMountable}
                onCheckedChange={setUserMountable}
              />
              User-mountable
            </label>
          </div>
        </Section>
      ) : null}

      <Section title="Mounts" error={mounts.error}>
        <DataTable
          rows={mounts.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Paths",
              render: (row) => `${row.source} → ${row.target}`,
            },
            {
              header: "Flags",
              render: (row) =>
                [
                  row.read_only ? "read-only" : "read-write",
                  row.user_mountable ? "user-mountable" : "admin-only",
                ].join(", "),
            },
            {
              header: "Nodes",
              render: (row) => row.nodes.join(", ") || "all",
            },
            {
              header: "Eggs",
              render: (row) => row.eggs.join(", ") || "all",
            },
            {
              header: "Servers",
              render: (row) => row.servers.join(", ") || "none",
            },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => setSelectedMountId(row.id)}
                  >
                    Associations
                  </Button>
                  {canUpdate ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={toggleReadOnly.isPending}
                      onClick={() => toggleReadOnly.mutate(row)}
                    >
                      {row.read_only ? "Make writable" : "Make read-only"}
                    </Button>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      Delete
                    </Button>
                  ) : null}
                </span>
              ),
            },
          ]}
        />
      </Section>

      {selected && canUpdate ? (
        <Section
          title={`Associations for ${selected.name}`}
          description="Associate the mount with nodes, eggs, or servers."
          error={
            associateNode.error ??
            unassociateNode.error ??
            associateEgg.error ??
            unassociateEgg.error ??
            associateServer.error ??
            unassociateServer.error
          }
        >
          <div className="flex flex-col gap-4">
            <div>
              <h3 className="text-sm font-medium">Nodes</h3>
              <div className="mt-2 flex flex-wrap gap-2">
                {selected.nodes.length === 0 ? (
                  <p className="text-sm text-muted-foreground">All nodes.</p>
                ) : (
                  selected.nodes.map((value) => (
                    <Button
                      key={value}
                      variant="outline"
                      size="sm"
                      disabled={unassociateNode.isPending}
                      onClick={() => unassociateNode.mutate(value)}
                    >
                      {value} ×
                    </Button>
                  ))
                )}
              </div>
              <FormRow
                submit="Add node"
                pending={associateNode.isPending}
                onSubmit={() => associateNode.mutate(undefined)}
              >
                <Field
                  id="mount-node-id"
                  label="Node id"
                  value={nodeId}
                  onChange={setNodeId}
                  required
                />
              </FormRow>
            </div>
            <div>
              <h3 className="text-sm font-medium">Eggs</h3>
              <div className="mt-2 flex flex-wrap gap-2">
                {selected.eggs.length === 0 ? (
                  <p className="text-sm text-muted-foreground">All eggs.</p>
                ) : (
                  selected.eggs.map((value) => (
                    <Button
                      key={value}
                      variant="outline"
                      size="sm"
                      disabled={unassociateEgg.isPending}
                      onClick={() => unassociateEgg.mutate(value)}
                    >
                      {value} ×
                    </Button>
                  ))
                )}
              </div>
              <FormRow
                submit="Add egg"
                pending={associateEgg.isPending}
                onSubmit={() => associateEgg.mutate(undefined)}
              >
                <Field
                  id="mount-egg-id"
                  label="Egg id"
                  value={eggId}
                  onChange={setEggId}
                  required
                />
              </FormRow>
            </div>
            <div>
              <h3 className="text-sm font-medium">Servers</h3>
              <div className="mt-2 flex flex-wrap gap-2">
                {selected.servers.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    No direct servers.
                  </p>
                ) : (
                  selected.servers.map((value) => (
                    <Button
                      key={value}
                      variant="outline"
                      size="sm"
                      disabled={unassociateServer.isPending}
                      onClick={() => unassociateServer.mutate(value)}
                    >
                      {value} ×
                    </Button>
                  ))
                )}
              </div>
              <FormRow
                submit="Add server"
                pending={associateServer.isPending}
                onSubmit={() => associateServer.mutate(undefined)}
              >
                <Field
                  id="mount-server-id"
                  label="Server id"
                  value={serverId}
                  onChange={setServerId}
                  required
                />
              </FormRow>
            </div>
          </div>
        </Section>
      ) : null}
    </div>
  )
}
