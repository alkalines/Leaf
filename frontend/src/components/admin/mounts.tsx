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
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

/// Shared mounts, their paths, flags, and node, egg, and server associations.
export function MountsScreen() {
  const account = useSession().data
  const { t } = useTranslation()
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
        title={t("admin.mounts.title")}
        description={t("admin.mounts.description")}
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {canCreate ? (
        <Section title={t("admin.mounts.create")} error={create.error}>
          <FormRow
            submit={t("admin.mounts.create")}
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <Field
              id="mount-name"
              label={t("common.name")}
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="mount-description"
              label={t("common.description")}
              value={description}
              onChange={setDescription}
            />
            <Field
              id="mount-source"
              label={t("admin.mounts.sourcePath")}
              value={source}
              onChange={setSource}
              required
            />
            <Field
              id="mount-target"
              label={t("admin.mounts.targetPath")}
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
              {t("admin.mounts.readOnly")}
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
              {t("admin.mounts.userMountable")}
            </label>
          </div>
        </Section>
      ) : null}

      <Section title={t("admin.mounts.list")} error={mounts.error}>
        <DataTable
          rows={mounts.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.paths"),
              render: (row) => `${row.source} → ${row.target}`,
            },
            {
              header: t("admin.mounts.flags"),
              render: (row) =>
                [
                  row.read_only
                    ? t("admin.mounts.readOnlyValue")
                    : t("admin.mounts.readWriteValue"),
                  row.user_mountable
                    ? t("admin.mounts.userMountableValue")
                    : t("admin.mounts.adminOnlyValue"),
                ].join(", "),
            },
            {
              header: t("admin.mounts.nodes"),
              render: (row) => row.nodes.join(", ") || t("admin.mounts.all"),
            },
            {
              header: t("admin.mounts.eggs"),
              render: (row) => row.eggs.join(", ") || t("admin.mounts.all"),
            },
            {
              header: t("admin.mounts.servers"),
              render: (row) => row.servers.join(", ") || t("common.none"),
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
                    {t("admin.mounts.associations")}
                  </Button>
                  {canUpdate ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={toggleReadOnly.isPending}
                      onClick={() => toggleReadOnly.mutate(row)}
                    >
                      {row.read_only
                        ? t("admin.mounts.makeWritable")
                        : t("admin.mounts.makeReadOnly")}
                    </Button>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      {t("common.delete")}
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
          title={t("admin.mounts.associationsFor", { name: selected.name })}
          description={t("admin.mounts.associationsDesc")}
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
              <h3 className="text-sm font-medium">{t("admin.mounts.nodes")}</h3>
              <div className="mt-2 flex flex-wrap gap-2">
                {selected.nodes.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t("admin.mounts.allNodes")}
                  </p>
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
                submit={t("admin.mounts.addNode")}
                pending={associateNode.isPending}
                onSubmit={() => associateNode.mutate(undefined)}
              >
                <Field
                  id="mount-node-id"
                  label={t("admin.mounts.nodeId")}
                  value={nodeId}
                  onChange={setNodeId}
                  required
                />
              </FormRow>
            </div>
            <div>
              <h3 className="text-sm font-medium">{t("admin.mounts.eggs")}</h3>
              <div className="mt-2 flex flex-wrap gap-2">
                {selected.eggs.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t("admin.mounts.allEggs")}
                  </p>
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
                submit={t("admin.mounts.addEgg")}
                pending={associateEgg.isPending}
                onSubmit={() => associateEgg.mutate(undefined)}
              >
                <Field
                  id="mount-egg-id"
                  label={t("admin.mounts.eggId")}
                  value={eggId}
                  onChange={setEggId}
                  required
                />
              </FormRow>
            </div>
            <div>
              <h3 className="text-sm font-medium">
                {t("admin.mounts.servers")}
              </h3>
              <div className="mt-2 flex flex-wrap gap-2">
                {selected.servers.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t("admin.mounts.noDirectServers")}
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
                submit={t("admin.mounts.addServer")}
                pending={associateServer.isPending}
                onSubmit={() => associateServer.mutate(undefined)}
              >
                <Field
                  id="mount-server-id"
                  label={t("admin.mounts.serverId")}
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
