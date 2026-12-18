import { useState } from "react"
import type { ServerView } from "@/client"
import {
  attachServerIso,
  createBackup,
  createBackupDownloadUrl,
  deleteBackup,
  detachServerIso,
  detachVolume,
  getServerFirewall,
  getServerHa,
  listBackupDestinations,
  listIsos,
  listServerBackups,
  listServerDisks,
  listServerRestores,
  listServerVolumes,
  removeServerFirewall,
  restoreBackup,
  restoreServerFromS3Key,
  restoreServerFromUrl,
  setServerConfiguration,
  setServerFirewallRules,
  setServerHa,
  updateBackup,
} from "@/client"
import { Button } from "@/components/ui/button"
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
import { useServerAccess } from "@/features/servers/access"
import { keys } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

/// Volumes and disks attached to a server.
export function VolumesTab({ server }: { server: ServerView }) {
  const { t } = useTranslation()
  const volumes = useList(["server", server.id, "volumes"], async () => {
    const { data } = await listServerVolumes({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const disks = useList(["server", server.id, "disks"], async () => {
    const { data } = await listServerDisks({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const detach = useAction(
    (id: string) =>
      detachVolume({
        path: { id },
        body: { hot_unplug: false },
        throwOnError: true,
      }),
    [["server", server.id, "volumes"]],
  )

  return (
    <div className="flex flex-col gap-4">
      <Section
        title={t("servers.volumes.title")}
        error={volumes.error ?? detach.error}
      >
        <DataTable
          rows={volumes.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.pool"), render: (row) => row.pool_id },
            {
              header: t("servers.volumes.sizeGb"),
              render: (row) => row.size_gb,
            },
            { header: t("common.format"), render: (row) => row.format },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={detach.isPending}
                  onClick={() => detach.mutate(row.id)}
                >
                  {t("servers.volumes.detach")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section title={t("servers.volumes.disks")} error={disks.error}>
        <DataTable
          rows={disks.data ?? []}
          rowKey={(row) => row.name}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.pool"), render: (row) => row.pool_id },
            {
              header: t("servers.volumes.sizeGb"),
              render: (row) => row.size_gb,
            },
            { header: t("common.format"), render: (row) => row.format },
          ]}
        />
      </Section>
    </div>
  )
}

/// Backups, restores, URL and S3 restores, and backup actions for a server.
export function BackupsTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const backups = useList(["server", server.id, "backups"], async () => {
    const { data } = await listServerBackups({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const restores = useList(["server", server.id, "restores"], async () => {
    const { data } = await listServerRestores({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const destinations = useList(
    ["resource", "backup-destinations"],
    async () => {
      const { data } = await listBackupDestinations({ throwOnError: true })

      return data?.data ?? []
    },
  )
  const [destinationId, setDestinationId] = useState("")
  const [backupType, setBackupType] = useText("manual")
  const [downloadUrl, setDownloadUrl] = useState("")
  const [restoreUrl, setRestoreUrl] = useText()
  const [restoreTruncate, setRestoreTruncate] = useState(false)
  const [s3HostId, setS3HostId] = useText()
  const [s3Key, setS3Key] = useText()
  const [s3Truncate, setS3Truncate] = useState(false)
  const invalidate = [
    ["server", server.id, "backups"],
    ["server", server.id, "restores"],
    keys.server(server.id),
  ]
  const create = useAction(async () => {
    await createBackup({
      body: {
        server_id: server.id,
        destination_id: destinationId,
        backup_type: backupType,
      },
      throwOnError: true,
    })
  }, invalidate)
  const restore = useAction(
    (id: string) => restoreBackup({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const toggleLock = useAction(
    (input: { id: string; locked: boolean }) =>
      updateBackup({
        path: { id: input.id },
        body: { locked: !input.locked },
        throwOnError: true,
      }),
    invalidate,
  )
  const remove = useAction(
    (id: string) => deleteBackup({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const download = useAction(async (id: string) => {
    const { data } = await createBackupDownloadUrl({
      path: { id },
      throwOnError: true,
    })
    setDownloadUrl(data?.url ?? "")
  }, invalidate)
  const restoreFromUrl = useAction(async () => {
    await restoreServerFromUrl({
      path: { id: server.id },
      body: { url: restoreUrl, truncate: restoreTruncate },
      throwOnError: true,
    })
  }, invalidate)
  const restoreFromS3 = useAction(async () => {
    await restoreServerFromS3Key({
      path: { id: server.id },
      body: {
        host_id: s3HostId,
        key: s3Key,
        truncate: s3Truncate,
      },
      throwOnError: true,
    })
  }, invalidate)

  const failure =
    backups.error ??
    restores.error ??
    destinations.error ??
    create.error ??
    restore.error ??
    toggleLock.error ??
    remove.error ??
    download.error ??
    restoreFromUrl.error ??
    restoreFromS3.error

  return (
    <div className="flex flex-col gap-4">
      <Section title={t("servers.backups.title")} error={failure}>
        {access.can("backup.create") ? (
          <FormRow
            submit={t("servers.backups.create")}
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <div className="flex flex-col gap-1.5">
              <SelectInput
                id="backup-destination"
                value={destinationId}
                onChange={setDestinationId}
              >
                <SelectOption value="">
                  {t("servers.backups.pickDestination")}
                </SelectOption>
                {(destinations.data ?? []).map((destination) => (
                  <SelectOption key={destination.id} value={destination.id}>
                    {destination.name}
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <Field
              id="backup-type"
              label={t("common.type")}
              value={backupType}
              onChange={setBackupType}
              required
            />
          </FormRow>
        ) : null}
        <DataTable
          rows={backups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.type"), render: (row) => row.backup_type },
            { header: t("common.status"), render: (row) => row.status },
            { header: t("common.created"), render: (row) => row.created_at },
            { header: t("common.size"), render: (row) => row.size_bytes },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  {access.can("backup.restore") ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={restore.isPending}
                      onClick={() => restore.mutate(row.id)}
                    >
                      {t("servers.backups.restore")}
                    </Button>
                  ) : null}
                  {access.can("backup.delete") ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={toggleLock.isPending}
                      onClick={() =>
                        toggleLock.mutate({ id: row.id, locked: row.locked })
                      }
                    >
                      {row.locked
                        ? t("servers.backups.unlock")
                        : t("servers.backups.lock")}
                    </Button>
                  ) : null}
                  {access.can("backup.download") ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={download.isPending}
                      onClick={() => download.mutate(row.id)}
                    >
                      {t("servers.backups.download")}
                    </Button>
                  ) : null}
                  {access.can("backup.delete") ? (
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
        {downloadUrl ? (
          <p role="status" className="text-xs break-all text-muted-foreground">
            {downloadUrl}
          </p>
        ) : null}
      </Section>

      {access.can("backup.restore") ? (
        <>
          <Section
            title={t("servers.backups.restoreUrl")}
            error={restoreFromUrl.error}
          >
            <FormRow
              submit={t("servers.backups.restoreUrlSubmit")}
              pending={restoreFromUrl.isPending}
              onSubmit={() => restoreFromUrl.mutate(undefined)}
            >
              <Field
                id="restore-url"
                label={t("servers.backups.publicArchiveUrl")}
                value={restoreUrl}
                onChange={setRestoreUrl}
                required
              />
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={restoreTruncate}
                  onChange={(event) => setRestoreTruncate(event.target.checked)}
                />
                {t("servers.backups.truncate")}
              </label>
            </FormRow>
          </Section>

          <Section
            title={t("servers.backups.restoreS3")}
            error={restoreFromS3.error}
          >
            <FormRow
              submit={t("servers.backups.restoreS3Submit")}
              pending={restoreFromS3.isPending}
              onSubmit={() => restoreFromS3.mutate(undefined)}
            >
              <Field
                id="restore-s3-host"
                label={t("servers.backups.backupHostId")}
                value={s3HostId}
                onChange={setS3HostId}
                required
              />
              <Field
                id="restore-s3-key"
                label={t("servers.backups.objectKey")}
                value={s3Key}
                onChange={setS3Key}
                required
              />
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={s3Truncate}
                  onChange={(event) => setS3Truncate(event.target.checked)}
                />
                {t("servers.backups.truncate")}
              </label>
            </FormRow>
          </Section>
        </>
      ) : null}

      <Section title={t("servers.backups.restores")} error={restores.error}>
        <DataTable
          rows={restores.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.status"), render: (row) => row.status },
            {
              header: t("common.source"),
              render: (row) =>
                row.source_url ??
                row.backup_id ??
                row.archive ??
                t("servers.backups.backup"),
            },
            { header: t("common.created"), render: (row) => row.created_at },
            { header: t("common.error"), render: (row) => row.error ?? "" },
          ]}
        />
      </Section>
    </div>
  )
}

/// The server firewall and its rules.
export function FirewallTab({ server }: { server: ServerView }) {
  const { t } = useTranslation()
  const firewall = useList(["server", server.id, "firewall"], async () => {
    const { data } = await getServerFirewall({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ? [data] : []
  })
  const [source, setSource] = useText("0.0.0.0/0")
  const [destination, setDestination] = useText("0.0.0.0/0")
  const [ports, setPorts] = useText("22")
  const [protocol, setProtocol] = useText("tcp")
  const [ruleAction, setRuleAction] = useText("allow")
  const saveRules = useAction(async () => {
    const current = firewall.data?.[0]?.rules ?? []
    await setServerFirewallRules({
      path: { id: server.id },
      body: {
        rules: [
          ...current,
          { action: ruleAction, source, destination, ports, protocol },
        ],
      },
      throwOnError: true,
    })
  }, [["server", server.id, "firewall"]])
  const clear = useAction(async () => {
    await removeServerFirewall({
      path: { id: server.id },
      throwOnError: true,
    })
  }, [["server", server.id, "firewall"]])

  return (
    <Section
      title={t("servers.firewall.title")}
      error={firewall.error ?? saveRules.error ?? clear.error}
    >
      <FormRow
        submit={t("servers.firewall.addRule")}
        pending={saveRules.isPending}
        onSubmit={() => saveRules.mutate(undefined)}
      >
        <Field
          id="firewall-rule-action"
          label={t("common.action")}
          value={ruleAction}
          onChange={setRuleAction}
          required
        />
        <Field
          id="firewall-rule-source"
          label={t("common.source")}
          value={source}
          onChange={setSource}
          required
        />
        <Field
          id="firewall-rule-destination"
          label={t("common.destination")}
          value={destination}
          onChange={setDestination}
          required
        />
        <Field
          id="firewall-rule-ports"
          label={t("common.ports")}
          value={ports}
          onChange={setPorts}
          required
        />
        <Field
          id="firewall-rule-protocol"
          label={t("common.protocol")}
          value={protocol}
          onChange={setProtocol}
          required
        />
      </FormRow>
      <DataTable
        rows={firewall.data?.[0]?.rules ?? []}
        rowKey={(row, index) => `${row.action}-${index}`}
        columns={[
          { header: t("common.action"), render: (row) => row.action },
          { header: t("common.source"), render: (row) => row.source },
          { header: t("common.destination"), render: (row) => row.destination },
          { header: t("common.ports"), render: (row) => row.ports },
          { header: t("common.protocol"), render: (row) => row.protocol },
        ]}
      />
      <Button
        variant="destructive"
        size="sm"
        disabled={clear.isPending}
        onClick={() => clear.mutate(undefined)}
      >
        {t("servers.firewall.clear")}
      </Button>
    </Section>
  )
}

/// Advanced VM configuration and high availability.
export function ConfigurationTab({ server }: { server: ServerView }) {
  const { t } = useTranslation()
  const advanced = server.advanced
  const [bootOrder, setBootOrder] = useText(advanced.boot_order.join(","))
  const [cpuMode, setCpuMode] = useText(advanced.cpu_mode)
  const [cpuTopology, setCpuTopology] = useText(
    (advanced.cpu_topology ?? []).join(","),
  )
  const [cpuPinning, setCpuPinning] = useText(advanced.cpu_pinning.join(","))
  const [numa, setNuma] = useState(advanced.numa ? "true" : "false")
  const [numaNode, setNumaNode] = useText(
    advanced.numa_node == null ? "" : String(advanced.numa_node),
  )
  const [diskCache, setDiskCache] = useText(advanced.disk_cache)
  const [ioMode, setIoMode] = useText(advanced.io_mode)
  const [iops, setIops] = useText(
    advanced.iops_limit == null ? "" : String(advanced.iops_limit),
  )
  const [bandwidth, setBandwidth] = useText(
    advanced.disk_bandwidth_limit_mbps == null
      ? ""
      : String(advanced.disk_bandwidth_limit_mbps),
  )
  const [overcommit, setOvercommit] = useText(
    String(advanced.memory_overcommit_percent / 100),
  )
  const [macAntiSpoofing, setMacAntiSpoofing] = useState(
    advanced.mac_anti_spoofing ? "true" : "false",
  )
  const save = useAction(async () => {
    await setServerConfiguration({
      path: { id: server.id },
      body: {
        boot_order: bootOrder
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
        cpu_mode: cpuMode,
        cpu_topology: cpuTopology
          .split(",")
          .map((value) => Number(value.trim()))
          .filter((value) => !Number.isNaN(value)),
        cpu_pinning: cpuPinning
          .split(",")
          .map((value) => Number(value.trim()))
          .filter((value) => !Number.isNaN(value)),
        numa: numa === "true",
        numa_node: numaNode === "" ? null : Number(numaNode),
        disk_cache: diskCache,
        io_mode: ioMode,
        iops_limit: iops === "" ? null : Number(iops),
        disk_bandwidth_limit_mbps: bandwidth === "" ? null : Number(bandwidth),
        memory_overcommit: Number(overcommit),
        mac_anti_spoofing: macAntiSpoofing === "true",
      },
      throwOnError: true,
    })
  }, [keys.server(server.id)])

  const isos = useList(["resource", "isos"], async () => {
    const { data } = await listIsos({ throwOnError: true })

    return data?.data ?? []
  })
  const [isoId, setIsoId] = useState("")
  const [isoSlot, setIsoSlot] = useState("primary")
  const [isoBoot, setIsoBoot] = useState("false")
  const attachIso = useAction(async () => {
    await attachServerIso({
      path: { id: server.id },
      body: {
        iso_id: isoId,
        slot: isoSlot,
        boot: isoBoot === "true",
      },
      throwOnError: true,
    })
  }, [keys.server(server.id)])
  const detachIso = useAction(
    async (slot: string) => {
      await detachServerIso({
        path: { id: server.id },
        body: { slot },
        throwOnError: true,
      })
    },
    [keys.server(server.id)],
  )
  const ha = useList(["server", server.id, "ha"], async () => {
    const { data } = await getServerHa({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ? [data] : []
  })
  const toggleHa = useAction(
    async (enabled: boolean) => {
      await setServerHa({
        path: { id: server.id },
        body: { enabled },
        throwOnError: true,
      })
    },
    [["server", server.id, "ha"]],
  )

  const haRecord = ha.data?.[0]

  const isoSection = (
    <Section
      title={t("servers.config.cdrom")}
      error={attachIso.error ?? detachIso.error}
    >
      <p className="text-sm text-muted-foreground">
        {t("servers.config.cdromStatus", {
          primary: server.advanced.cdrom_primary ?? t("servers.config.empty"),
          secondary:
            server.advanced.cdrom_secondary ?? t("servers.config.empty"),
        })}
      </p>
      <FormRow
        submit={t("servers.config.attachIso")}
        pending={attachIso.isPending}
        onSubmit={() => attachIso.mutate(undefined)}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput id="iso-select" value={isoId} onChange={setIsoId}>
            <SelectOption value="">{t("servers.config.pickIso")}</SelectOption>
            {(isos.data ?? []).map((iso) => (
              <SelectOption key={iso.id} value={iso.id}>
                {iso.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <SelectInput id="iso-slot" value={isoSlot} onChange={setIsoSlot}>
            <SelectOption value="primary">
              {t("servers.config.primary")}
            </SelectOption>
            <SelectOption value="secondary">
              {t("servers.config.secondary")}
            </SelectOption>
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <SelectInput id="iso-boot" value={isoBoot} onChange={setIsoBoot}>
            <SelectOption value="false">
              {t("servers.config.bootFromDisk")}
            </SelectOption>
            <SelectOption value="true">
              {t("servers.config.bootFromCdrom")}
            </SelectOption>
          </SelectInput>
        </div>
      </FormRow>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          disabled={detachIso.isPending}
          onClick={() => detachIso.mutate("primary")}
        >
          {t("servers.config.detachPrimary")}
        </Button>
        <Button
          variant="outline"
          size="sm"
          disabled={detachIso.isPending}
          onClick={() => detachIso.mutate("secondary")}
        >
          {t("servers.config.detachSecondary")}
        </Button>
      </div>
    </Section>
  )

  return (
    <div className="flex flex-col gap-4">
      <Section title={t("servers.config.advanced")} error={save.error}>
        <FormRow
          submit={t("servers.config.save")}
          pending={save.isPending}
          onSubmit={() => save.mutate(undefined)}
        >
          <Field
            id="config-boot-order"
            label={t("servers.config.bootOrder")}
            value={bootOrder}
            onChange={setBootOrder}
          />
          <Field
            id="config-cpu-mode"
            label={t("servers.config.cpuMode")}
            value={cpuMode}
            onChange={setCpuMode}
          />
          <Field
            id="config-cpu-topology"
            label={t("servers.config.cpuTopology")}
            value={cpuTopology}
            onChange={setCpuTopology}
          />
          <Field
            id="config-cpu-pinning"
            label={t("servers.config.cpuPinning")}
            value={cpuPinning}
            onChange={setCpuPinning}
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput id="config-numa" value={numa} onChange={setNuma}>
              <SelectOption value="false">
                {t("servers.config.numaOff")}
              </SelectOption>
              <SelectOption value="true">
                {t("servers.config.numaOn")}
              </SelectOption>
            </SelectInput>
          </div>
          <Field
            id="config-numa-node"
            label={t("servers.config.numaNode")}
            value={numaNode}
            onChange={setNumaNode}
          />
          <Field
            id="config-disk-cache"
            label={t("servers.config.diskCache")}
            value={diskCache}
            onChange={setDiskCache}
          />
          <Field
            id="config-io-mode"
            label={t("servers.config.ioMode")}
            value={ioMode}
            onChange={setIoMode}
          />
          <Field
            id="config-iops"
            label={t("servers.config.iops")}
            type="number"
            value={iops}
            onChange={setIops}
          />
          <Field
            id="config-bandwidth"
            label={t("servers.config.bandwidth")}
            type="number"
            value={bandwidth}
            onChange={setBandwidth}
          />
          <Field
            id="config-overcommit"
            label={t("servers.config.overcommit")}
            value={overcommit}
            onChange={setOvercommit}
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="config-mac-anti-spoofing"
              value={macAntiSpoofing}
              onChange={setMacAntiSpoofing}
            >
              <SelectOption value="false">
                {t("servers.config.antiSpoofOff")}
              </SelectOption>
              <SelectOption value="true">
                {t("servers.config.antiSpoofOn")}
              </SelectOption>
            </SelectInput>
          </div>
        </FormRow>
      </Section>

      {isoSection}

      <Section
        title={t("servers.config.highAvailability")}
        error={ha.error ?? toggleHa.error}
      >
        {haRecord ? (
          <p className="text-sm text-muted-foreground">
            {t(
              haRecord.enabled
                ? "servers.config.haEnabled"
                : "servers.config.haDisabled",
              { node: haRecord.original_node },
            )}
            {haRecord.failover_node
              ? t("servers.config.haFailover", {
                  node: haRecord.failover_node,
                })
              : ""}
          </p>
        ) : null}
        <Button
          variant="outline"
          disabled={toggleHa.isPending}
          onClick={() => toggleHa.mutate(!(haRecord?.enabled ?? false))}
        >
          {haRecord?.enabled
            ? t("servers.config.disableHa")
            : t("servers.config.enableHa")}
        </Button>
      </Section>
    </div>
  )
}
