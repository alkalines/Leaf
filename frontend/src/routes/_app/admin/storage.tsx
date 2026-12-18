import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  attachVolume,
  createStoragePool,
  createStorageServer,
  createVolume,
  deleteStoragePool,
  deleteVolume,
  detachVolume,
  listOrphanedDisks,
  listStoragePools,
  listStorageServers,
  listVolumes,
  removeOrphanedDisk,
  resizeVolume,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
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
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/admin/storage")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "storage list",
      "volume list",
    ])
  },
  component: StorageScreen,
})

function StorageScreen() {
  const { t } = useTranslation()
  const pools = useList(["storage", "pools"], async () => {
    const { data } = await listStoragePools({ throwOnError: true })

    return data?.data ?? []
  })
  const servers = useList(["storage", "servers"], async () => {
    const { data } = await listStorageServers({ throwOnError: true })

    return data?.data ?? []
  })
  const volumes = useList(["storage", "volumes"], async () => {
    const { data } = await listVolumes({ throwOnError: true })

    return data?.data ?? []
  })
  const orphans = useList(["storage", "orphans"], async () => {
    const { data } = await listOrphanedDisks({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [
    ["storage", "pools"],
    ["storage", "servers"],
    ["storage", "volumes"],
    ["storage", "orphans"],
  ]

  const removePool = useAction(
    (id: string) => deleteStoragePool({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeVolume = useAction(
    (id: string) => deleteVolume({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const attach = useAction(
    (input: { id: string; serverId: string }) =>
      attachVolume({
        path: { id: input.id },
        body: { server_id: input.serverId, hot_plug: false },
        throwOnError: true,
      }),
    invalidate,
  )
  const detach = useAction(
    (id: string) =>
      detachVolume({
        path: { id },
        body: { hot_unplug: false },
        throwOnError: true,
      }),
    invalidate,
  )
  const resize = useAction(
    (input: { id: string; sizeGb: number }) =>
      resizeVolume({
        path: { id: input.id },
        body: { size_gb: input.sizeGb },
        throwOnError: true,
      }),
    invalidate,
  )
  const removeOrphan = useAction(
    (id: string) =>
      removeOrphanedDisk({
        path: { id },
        query: { confirm: true },
        throwOnError: true,
      }),
    invalidate,
  )

  const [poolName, setPoolName] = useText()
  const [poolKind, setPoolKind] = useText("file")
  const [poolPath, setPoolPath] = useText()
  const createPool = useAction(async () => {
    await createStoragePool({
      body: { name: poolName, kind: poolKind, path: poolPath },
      throwOnError: true,
    })
  }, invalidate)

  const [serverName, setServerName] = useText()
  const [serverKind, setServerKind] = useText("ssh")
  const [serverAddress, setServerAddress] = useText()
  const createServer = useAction(async () => {
    await createStorageServer({
      body: { name: serverName, kind: serverKind, address: serverAddress },
      throwOnError: true,
    })
  }, invalidate)

  const [volumeName, setVolumeName] = useText()
  const [volumePool, setVolumePool] = useText()
  const [volumeSize, setVolumeSize] = useText("10")
  const [volumeFormat, setVolumeFormat] = useText("raw")
  const createVolumeAction = useAction(async () => {
    await createVolume({
      body: {
        name: volumeName,
        pool_id: volumePool,
        size_gb: Number(volumeSize),
        format: volumeFormat,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [attachTarget, setAttachTarget] = useState<Record<string, string>>({})
  const [resizeTarget, setResizeTarget] = useState<Record<string, string>>({})

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.storage.title")}
        description={t("admin.storage.description")}
      />

      <Section
        title={t("admin.storage.pools")}
        error={pools.error ?? createPool.error ?? removePool.error}
      >
        <FormRow
          submit={t("admin.storage.createPool")}
          pending={createPool.isPending}
          onSubmit={() => createPool.mutate(undefined)}
        >
          <Field
            id="pool-name"
            label={t("common.name")}
            value={poolName}
            onChange={setPoolName}
            required
          />
          <Field
            id="pool-kind"
            label={t("common.kind")}
            value={poolKind}
            onChange={setPoolKind}
            required
          />
          <Field
            id="pool-path"
            label={t("common.path")}
            value={poolPath}
            onChange={setPoolPath}
            required
          />
        </FormRow>
        <DataTable
          rows={pools.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.kind"), render: (row) => row.kind },
            { header: t("common.path"), render: (row) => row.path },
            {
              header: t("admin.storage.used"),
              render: (row) =>
                row.used_bytes == null ? t("common.unknown") : row.used_bytes,
            },
            {
              header: t("admin.storage.total"),
              render: (row) =>
                row.total_bytes == null ? t("common.unknown") : row.total_bytes,
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removePool.isPending}
                  onClick={() => removePool.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.storage.servers")}
        error={servers.error ?? createServer.error}
      >
        <FormRow
          submit={t("admin.storage.addServer")}
          pending={createServer.isPending}
          onSubmit={() => createServer.mutate(undefined)}
        >
          <Field
            id="storage-server-name"
            label={t("common.name")}
            value={serverName}
            onChange={setServerName}
            required
          />
          <Field
            id="storage-server-kind"
            label={t("common.kind")}
            value={serverKind}
            onChange={setServerKind}
            required
          />
          <Field
            id="storage-server-address"
            label={t("common.address")}
            value={serverAddress}
            onChange={setServerAddress}
            required
          />
        </FormRow>
        <DataTable
          rows={servers.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.kind"), render: (row) => row.kind },
            { header: t("common.address"), render: (row) => row.address },
            {
              header: t("admin.storage.credentials"),
              render: (row) =>
                row.has_credentials
                  ? t("admin.storage.stored")
                  : t("common.none"),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.storage.volumes")}
        error={
          volumes.error ??
          createVolumeAction.error ??
          removeVolume.error ??
          attach.error ??
          detach.error ??
          resize.error
        }
      >
        <FormRow
          submit={t("admin.storage.createVolume")}
          pending={createVolumeAction.isPending}
          onSubmit={() => createVolumeAction.mutate(undefined)}
        >
          <Field
            id="volume-name"
            label={t("common.name")}
            value={volumeName}
            onChange={setVolumeName}
            required
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="volume-pool"
              value={volumePool}
              onChange={setVolumePool}
            >
              <SelectOption value="">
                {t("admin.storage.pickPool")}
              </SelectOption>
              {(pools.data ?? []).map((pool) => (
                <SelectOption key={pool.id} value={pool.id}>
                  {pool.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="volume-size"
            label={t("admin.storage.sizeGb")}
            type="number"
            value={volumeSize}
            onChange={setVolumeSize}
            required
          />
          <Field
            id="volume-format"
            label={t("common.format")}
            value={volumeFormat}
            onChange={setVolumeFormat}
            required
          />
        </FormRow>
        <DataTable
          rows={volumes.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("admin.storage.pool"), render: (row) => row.pool_id },
            { header: t("admin.storage.sizeGb"), render: (row) => row.size_gb },
            { header: t("common.format"), render: (row) => row.format },
            {
              header: t("admin.storage.server"),
              render: (row) =>
                row.server_id ? (
                  <span className="flex items-center gap-2">
                    {row.server_id}
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={detach.isPending}
                      onClick={() => detach.mutate(row.id)}
                    >
                      {t("admin.storage.detach")}
                    </Button>
                  </span>
                ) : (
                  <span className="flex items-center gap-2">
                    <Input
                      aria-label={t("admin.storage.serverFor", {
                        name: row.name,
                      })}
                      placeholder={t("admin.storage.serverId")}
                      value={attachTarget[row.id] ?? ""}
                      onChange={(event) =>
                        setAttachTarget((previous) => ({
                          ...previous,
                          [row.id]: event.target.value,
                        }))
                      }
                    />
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={
                        attach.isPending || (attachTarget[row.id] ?? "") === ""
                      }
                      onClick={() =>
                        attach.mutate({
                          id: row.id,
                          serverId: attachTarget[row.id] ?? "",
                        })
                      }
                    >
                      {t("admin.storage.attach")}
                    </Button>
                  </span>
                ),
            },
            {
              header: t("admin.storage.resize"),
              render: (row) => (
                <span className="flex items-center gap-2">
                  <Input
                    aria-label={t("admin.storage.newSizeFor", {
                      name: row.name,
                    })}
                    type="number"
                    placeholder="GB"
                    value={resizeTarget[row.id] ?? ""}
                    onChange={(event) =>
                      setResizeTarget((previous) => ({
                        ...previous,
                        [row.id]: event.target.value,
                      }))
                    }
                  />
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={
                      resize.isPending || (resizeTarget[row.id] ?? "") === ""
                    }
                    onClick={() =>
                      resize.mutate({
                        id: row.id,
                        sizeGb: Number(resizeTarget[row.id] ?? "0"),
                      })
                    }
                  >
                    {t("admin.storage.resize")}
                  </Button>
                </span>
              ),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeVolume.isPending}
                  onClick={() => removeVolume.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.storage.orphanedDisks")}
        error={orphans.error ?? removeOrphan.error}
      >
        <DataTable
          rows={orphans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.node"), render: (row) => row.node_id },
            { header: t("admin.storage.pool"), render: (row) => row.pool_id },
            { header: t("admin.storage.sizeGb"), render: (row) => row.size_gb },
            { header: t("common.format"), render: (row) => row.format },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeOrphan.isPending}
                  onClick={() => removeOrphan.mutate(row.id)}
                >
                  {t("common.remove")}
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
