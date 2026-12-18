import { useState } from "react"
import type { ServerView } from "@/client"
import {
  getServerInstallLogs,
  getServerResources,
  setServerInstallState,
  setServerSkipInstallScripts,
  updateServer,
  updateServerLimits,
} from "@/client"
import { hasPermission } from "@/components/admin/permissions"
import { Button } from "@/components/ui/button"
import {
  Field,
  FormRow,
  Section,
  useAction,
  useText,
} from "@/features/admin/kit"
import { useServerAccess } from "@/features/servers/access"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

function parseLimit(value: string): number | null {
  const parsed = Number.parseInt(value, 10)

  return Number.isNaN(parsed) ? null : parsed
}

/// Server settings: rename, description, current usage, and the
/// administrator-only limits, install state, and install logs.
export function SettingsTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const session = useSession()
  const isAdmin = session.data
    ? hasPermission(session.data, "server update")
    : false
  const invalidate = [keys.server(server.id), keys.servers]

  const [name, setName] = useText(server.name)
  const [description, setDescription] = useText(server.description ?? "")
  const rename = useAction(async () => {
    await updateServer({
      path: { id: server.id },
      body: { name: name.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const describe = useAction(async () => {
    await updateServer({
      path: { id: server.id },
      body: { description },
      throwOnError: true,
    })
  }, invalidate)

  const [usage, setUsage] = useState("")
  const readUsage = useAction(async () => {
    const { data } = await getServerResources({
      path: { id: server.id },
      throwOnError: true,
    })
    setUsage(
      `CPU ${(data.cpu_centi / 100).toFixed(2)}%, memory ${data.memory_used_mb} of ${data.memory_limit_display}, disk ${data.disk_used_gb} GB`,
    )
  }, [])

  const [swap, setSwap] = useText(String(server.swap_mb))
  const [ioWeight, setIoWeight] = useText(String(server.io_weight))
  const [cpuPercent, setCpuPercent] = useText(String(server.cpu_percent))
  const [databaseLimit, setDatabaseLimit] = useText(
    String(server.database_limit),
  )
  const [allocationLimit, setAllocationLimit] = useText(
    String(server.allocation_limit),
  )
  const [backupLimit, setBackupLimit] = useText(String(server.backup_limit))
  const saveLimits = useAction(async () => {
    await updateServerLimits({
      path: { id: server.id },
      body: {
        swap_mb: parseLimit(swap),
        io_weight: parseLimit(ioWeight),
        cpu_percent: parseLimit(cpuPercent),
        database_limit: parseLimit(databaseLimit),
        allocation_limit: parseLimit(allocationLimit),
        backup_limit: parseLimit(backupLimit),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [installLogs, setInstallLogs] = useState("")
  const readInstallLogs = useAction(async () => {
    const { data } = await getServerInstallLogs({
      path: { id: server.id },
      throwOnError: true,
    })
    setInstallLogs(data.logs)
  }, [])
  const setInstalled = useAction(
    (installed: boolean) =>
      setServerInstallState({
        path: { id: server.id },
        body: { installed },
        throwOnError: true,
      }),
    invalidate,
  )
  const skipScripts = useAction(
    (skip: boolean) =>
      setServerSkipInstallScripts({
        path: { id: server.id },
        body: { skip },
        throwOnError: true,
      }),
    invalidate,
  )

  return (
    <div className="flex flex-col gap-4">
      <Section
        title={t("servers.settings.general")}
        error={rename.error ?? describe.error}
      >
        {access.can("settings.rename") ? (
          <FormRow
            submit={t("servers.settings.rename")}
            pending={rename.isPending}
            onSubmit={() => rename.mutate(undefined)}
          >
            <Field
              id="server-name"
              label={t("common.name")}
              value={name}
              onChange={setName}
              required
            />
          </FormRow>
        ) : null}
        {access.can("settings.description") ? (
          <FormRow
            submit={t("servers.settings.saveDescription")}
            pending={describe.isPending}
            onSubmit={() => describe.mutate(undefined)}
          >
            <Field
              id="server-description"
              label={t("common.description")}
              value={description}
              onChange={setDescription}
            />
          </FormRow>
        ) : null}
      </Section>

      <Section
        title={t("servers.settings.currentUsage")}
        error={readUsage.error}
      >
        <div className="flex flex-wrap items-center gap-3">
          <Button
            variant="outline"
            size="sm"
            disabled={readUsage.isPending}
            onClick={() => readUsage.mutate(undefined)}
          >
            {t("servers.settings.readUsage")}
          </Button>
          {usage === "" ? null : (
            <p role="status" className="text-sm text-muted-foreground">
              {usage}
            </p>
          )}
        </div>
      </Section>

      {isAdmin ? (
        <>
          <Section
            title={t("servers.settings.limits")}
            description={t("servers.settings.limitsDescription")}
            error={saveLimits.error}
          >
            <FormRow
              submit={t("servers.settings.saveLimits")}
              pending={saveLimits.isPending}
              onSubmit={() => saveLimits.mutate(undefined)}
            >
              <Field
                id="limit-swap"
                label={t("servers.settings.swap")}
                value={swap}
                onChange={setSwap}
              />
              <Field
                id="limit-io"
                label={t("servers.settings.ioWeight")}
                value={ioWeight}
                onChange={setIoWeight}
              />
              <Field
                id="limit-cpu"
                label={t("servers.settings.cpuPercent")}
                value={cpuPercent}
                onChange={setCpuPercent}
              />
              <Field
                id="limit-databases"
                label={t("servers.settings.databases")}
                value={databaseLimit}
                onChange={setDatabaseLimit}
              />
              <Field
                id="limit-allocations"
                label={t("servers.settings.allocations")}
                value={allocationLimit}
                onChange={setAllocationLimit}
              />
              <Field
                id="limit-backups"
                label={t("servers.settings.backups")}
                value={backupLimit}
                onChange={setBackupLimit}
              />
            </FormRow>
          </Section>

          <Section
            title={t("servers.settings.installation")}
            description={
              server.installed
                ? server.install_time
                  ? t("servers.settings.installedOn", {
                      time: server.install_time,
                    })
                  : `${t("servers.settings.installed")}.`
                : t("servers.settings.notInstalled")
            }
            error={
              setInstalled.error ?? skipScripts.error ?? readInstallLogs.error
            }
          >
            <div className="flex flex-wrap gap-2">
              <Button
                variant="outline"
                size="sm"
                disabled={setInstalled.isPending}
                onClick={() => setInstalled.mutate(!server.installed)}
              >
                {server.installed
                  ? t("servers.settings.markUninstalled")
                  : t("servers.settings.markInstalled")}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={skipScripts.isPending}
                onClick={() => skipScripts.mutate(!server.skip_install_scripts)}
              >
                {server.skip_install_scripts
                  ? t("servers.settings.runScripts")
                  : t("servers.settings.skipScripts")}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={readInstallLogs.isPending}
                onClick={() => readInstallLogs.mutate(undefined)}
              >
                {t("servers.settings.showLogs")}
              </Button>
            </div>
            {installLogs === "" ? null : (
              <pre className="max-h-64 overflow-auto rounded-lg border bg-muted p-3 text-xs">
                {installLogs}
              </pre>
            )}
          </Section>
        </>
      ) : null}
    </div>
  )
}
