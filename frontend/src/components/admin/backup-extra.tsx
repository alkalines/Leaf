import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import {
  createBackupHost,
  createServerFromBackup,
  deleteBackupHost,
  getBackupSettings,
  listBackupHostSchemas,
  listBackupHosts,
  listOrphanedBackups,
  saveBackupSettings,
} from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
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
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { hasPermission } from "./permissions"

function parseConfiguration(value: string): Record<string, string> {
  const configuration: Record<string, string> = {}
  for (const line of value.split("\n")) {
    const separator = line.indexOf("=")
    if (separator > 0) {
      configuration[line.slice(0, separator).trim()] = line
        .slice(separator + 1)
        .trim()
    }
  }
  return configuration
}

/// Backup hosts with their storage schema, node associations, and
/// configuration.
export function BackupHostsSection() {
  const { t } = useTranslation()
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "backup create") : false
  const canDelete = account ? hasPermission(account, "backup delete") : false
  const [name, setName] = useText()
  const [schema, setSchema] = useText("node_local")
  const [nodes, setNodes] = useText()
  const [configuration, setConfiguration] = useText()

  const schemas = useList(["backups", "host-schemas"], async () => {
    const { data } = await listBackupHostSchemas({ throwOnError: true })

    return data?.data ?? []
  })
  const hosts = useList(["backups", "hosts"], async () => {
    const { data } = await listBackupHosts({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [["backups", "hosts"]]
  const create = useAction(async () => {
    await createBackupHost({
      body: {
        name,
        schema,
        nodes: nodes
          .split(",")
          .map((item) => item.trim())
          .filter((item) => item !== ""),
        configuration: parseConfiguration(configuration),
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteBackupHost({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const failure = schemas.error ?? hosts.error ?? create.error ?? remove.error

  return (
    <Section
      title={t("admin.backups.hosts")}
      description={t("admin.backups.hostsDesc")}
      error={failure}
    >
      {canCreate ? (
        <FormRow
          submit={t("admin.backups.createHost")}
          pending={create.isPending}
          onSubmit={() => create.mutate(undefined)}
        >
          <Field
            id="backup-host-name"
            label={t("common.name")}
            value={name}
            onChange={setName}
            required
          />
          <Field
            id="backup-host-nodes"
            label={t("admin.backups.nodeIds")}
            value={nodes}
            onChange={setNodes}
          />
          <div className="flex flex-col gap-1.5">
            <label htmlFor="backup-host-schema" className="text-sm font-medium">
              {t("admin.backups.schema")}
            </label>
            <SelectInput
              id="backup-host-schema"
              value={schema}
              onChange={setSchema}
              className="w-48"
            >
              {(schemas.data ?? []).length === 0 ? (
                <SelectOption value="node_local">node_local</SelectOption>
              ) : (
                (schemas.data ?? []).map((entry) => (
                  <SelectOption key={entry.name} value={entry.name}>
                    {entry.label}
                  </SelectOption>
                ))
              )}
            </SelectInput>
          </div>
          <div className="flex flex-col gap-1.5">
            <label
              htmlFor="backup-host-configuration"
              className="text-sm font-medium"
            >
              {t("admin.backups.configuration")}
            </label>
            <Input
              id="backup-host-configuration"
              value={configuration}
              onChange={(event) => setConfiguration(event.target.value)}
            />
          </div>
        </FormRow>
      ) : null}
      <DataTable
        rows={hosts.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          { header: t("common.name"), render: (row) => row.name },
          { header: t("admin.backups.schema"), render: (row) => row.schema },
          {
            header: t("admin.backups.scope"),
            render: (row) =>
              row.global ? t("admin.backups.global") : t("admin.backups.nodes"),
          },
          {
            header: t("admin.nav.section.nodes"),
            render: (row) =>
              row.nodes.join(", ") || t("admin.backups.nodesAll"),
          },
          {
            header: "",
            render: (row) =>
              canDelete ? (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}

/// Backup selection, throttle, and pruning settings.
export function BackupSettingsSection() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "backup update") : false
  const [pruneAge, setPruneAge] = useState("0")
  const [randomHost, setRandomHost] = useState(false)
  const [throttleLimit, setThrottleLimit] = useState("0")
  const [throttlePeriod, setThrottlePeriod] = useState("0")

  const settings = useQuery({
    queryKey: ["backups", "settings"],
    queryFn: async () => {
      try {
        const { data } = await getBackupSettings({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    if (!settings.data) {
      return
    }
    setPruneAge(String(settings.data.prune_age_seconds))
    setRandomHost(settings.data.random_host_selection)
    setThrottleLimit(String(settings.data.throttle?.limit ?? 0))
    setThrottlePeriod(String(settings.data.throttle?.period_seconds ?? 0))
  }, [settings.data])

  const save = useMutation({
    mutationFn: async () => {
      const { data } = await saveBackupSettings({
        body: {
          prune_age_seconds: Number(pruneAge),
          random_host_selection: randomHost,
          throttle_limit: Number(throttleLimit),
          throttle_period_seconds: Number(throttlePeriod),
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["backups", "settings"], data)
      toast.success(t("admin.backups.saved"))
    },
  })

  const failure = settings.error ?? save.error

  return (
    <Section title={t("admin.backups.settings")} error={failure}>
      <SettingsGroup title={t("admin.backups.selectionPruning")}>
        <SettingsRow
          title={t("admin.backups.pruneAge")}
          description={t("admin.backups.pruneAgeDesc")}
          htmlFor="backup-prune-age"
        >
          <Input
            id="backup-prune-age"
            type="number"
            className="w-32"
            value={pruneAge}
            disabled={!canUpdate}
            onChange={(event) => setPruneAge(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title={t("admin.backups.randomHost")}
          description={t("admin.backups.randomHostDesc")}
          htmlFor="backup-random-host"
        >
          <Switch
            id="backup-random-host"
            checked={randomHost}
            disabled={!canUpdate}
            onCheckedChange={setRandomHost}
          />
        </SettingsRow>
        <SettingsRow
          title={t("admin.backups.throttleLimit")}
          description={t("admin.backups.throttleLimitDesc")}
          htmlFor="backup-throttle-limit"
        >
          <Input
            id="backup-throttle-limit"
            type="number"
            className="w-32"
            value={throttleLimit}
            disabled={!canUpdate}
            onChange={(event) => setThrottleLimit(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title={t("admin.backups.throttlePeriod")}
          description={t("admin.backups.throttlePeriodDesc")}
          htmlFor="backup-throttle-period"
        >
          <Input
            id="backup-throttle-period"
            type="number"
            className="w-32"
            value={throttlePeriod}
            disabled={!canUpdate}
            onChange={(event) => setThrottlePeriod(event.target.value)}
          />
        </SettingsRow>
      </SettingsGroup>
      <div className="flex justify-end">
        <Button
          type="button"
          disabled={!canUpdate || save.isPending}
          onClick={() => save.mutate(undefined)}
        >
          {save.isPending
            ? t("common.savingDots")
            : t("admin.backups.saveSettings")}
        </Button>
      </div>
    </Section>
  )
}

/// Backups whose server was deleted with keep-backups requested.
export function OrphanedBackupsSection() {
  const { t } = useTranslation()
  const account = useSession().data
  const canCreateServer = account
    ? hasPermission(account, "server create")
    : false
  const [nodeId, setNodeId] = useText()
  const orphans = useList(["backups", "orphaned"], async () => {
    const { data } = await listOrphanedBackups({ throwOnError: true })

    return data?.data ?? []
  })
  const createServer = useAction(
    (backupId: string) =>
      createServerFromBackup({
        path: { id: backupId },
        body: {
          node_id: nodeId.trim(),
          name: null,
        },
        throwOnError: true,
      }),
    [["backups", "orphaned"], ["servers"]],
  )

  return (
    <Section
      title={t("admin.backups.orphaned")}
      description={t("admin.backups.orphanedDesc")}
      error={orphans.error ?? createServer.error}
    >
      {canCreateServer ? (
        <Field
          id="orphan-node-id"
          label={t("admin.backups.targetNodeId")}
          value={nodeId}
          onChange={setNodeId}
        />
      ) : null}
      <DataTable
        rows={orphans.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          { header: t("common.name"), render: (row) => row.name },
          { header: t("common.status"), render: (row) => row.status },
          { header: t("common.size"), render: (row) => row.size_bytes },
          {
            header: "",
            render: (row) =>
              canCreateServer ? (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={createServer.isPending || nodeId.trim() === ""}
                  onClick={() => createServer.mutate(row.id)}
                >
                  {t("admin.backups.createServer")}
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}
