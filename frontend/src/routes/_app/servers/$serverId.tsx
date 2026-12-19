import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute, useNavigate } from "@tanstack/react-router"
import { useEffect, useRef, useState } from "react"
import {
  getServer,
  listPowerActions,
  listServerAddresses,
  removeServer,
  requestPower,
} from "@/client"
import { hasAnyPermission, hasPermission } from "@/components/admin/permissions"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import {
  ServerAccessProvider,
  useServerAccessQuery,
} from "@/features/servers/access"
import { Console } from "@/features/servers/console"
import { ActivityTab } from "@/features/servers/detail/activity"
import { AllocationsTab } from "@/features/servers/detail/allocations"
import { DatabasesTab } from "@/features/servers/detail/databases"
import {
  BackupsTab,
  ConfigurationTab,
  FirewallTab,
  VolumesTab,
} from "@/features/servers/detail/infrastructure"
import { LifecycleTab } from "@/features/servers/detail/lifecycle"
import { MountsTab } from "@/features/servers/detail/mounts"
import { NotificationsTab } from "@/features/servers/detail/notifications"
import { SchedulesTab } from "@/features/servers/detail/schedules"
import { SettingsTab } from "@/features/servers/detail/settings"
import { StartupTab } from "@/features/servers/detail/startup"
import { SubusersTab } from "@/features/servers/detail/subusers"
import { visibleServerTabs } from "@/features/servers/detail/tabs"
import {
  ConsoleSettingsTab,
  ContainersTab,
  FilesTab,
  ToolsTab,
} from "@/features/servers/detail/tools"
import { TransfersTab } from "@/features/servers/detail/transfers"
import { WebhooksTab } from "@/features/servers/detail/webhooks"
import { type Reading, StatsChart } from "@/features/servers/stats-chart"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { RenderHook } from "@/lib/render-hooks"
import { connect, socketUrl } from "@/lib/socket"

export const Route = createFileRoute("/_app/servers/$serverId")({
  component: ServerDetail,
})

function ServerDetail() {
  const { t } = useTranslation()
  const { serverId } = Route.useParams()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const session = useSession()
  const [readings, setReadings] = useState<Reading[]>([])
  const socket = useRef<ReturnType<typeof connect> | null>(null)

  const server = useQuery({
    queryKey: keys.server(serverId),
    queryFn: async () => {
      try {
        const { data } = await getServer({
          path: { id: serverId },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
    // A server the worker is still driving keeps changing, so the page follows
    // it until it settles.
    refetchInterval: (query) =>
      query.state.data?.status === "provisioning" ||
      query.state.data?.status === "deleting"
        ? 1_000
        : false,
  })

  const history = useQuery({
    queryKey: keys.powerActions(serverId),
    queryFn: async () => {
      try {
        const { data } = await listPowerActions({
          path: { id: serverId },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const addresses = useQuery({
    queryKey: keys.resource(`server-addresses-${serverId}`),
    queryFn: async () => {
      try {
        const { data } = await listServerAddresses({
          path: { id: serverId },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })

  const power = useMutation({
    mutationFn: async (action: string) => {
      await requestPower({
        path: { id: serverId },
        body: { action },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.server(serverId) })
      void queryClient.invalidateQueries({
        queryKey: keys.powerActions(serverId),
      })
    },
  })

  const remove = useMutation({
    mutationFn: async () => {
      await removeServer({ path: { id: serverId }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.servers })
      void navigate({ to: "/servers" })
    },
  })

  const accessQuery = useServerAccessQuery(serverId)

  const isRunning = server.data?.status === "running"

  // The chart follows the server's own stream, which is the same one the API
  // E2E proves.
  useEffect(() => {
    if (!isRunning) {
      return
    }

    const live = connect({
      url: socketUrl(`/api/v1/servers/${serverId}/stats/stream`),
      onMessage: (data) => {
        if (typeof data !== "string") {
          return
        }

        try {
          const reading = JSON.parse(data) as {
            cpu_centi: number
            memory_used_mb: number
            rx_bytes: number
            tx_bytes: number
          }

          setReadings((previous) =>
            [
              ...previous,
              {
                cpu: reading.cpu_centi / 100,
                memory: reading.memory_used_mb,
                rx: reading.rx_bytes / (1024 * 1024),
                tx: reading.tx_bytes / (1024 * 1024),
              },
            ].slice(-60),
          )
        } catch {
          // A frame that is not JSON is not a reading; ignore it.
        }
      },
    })
    socket.current = live

    return () => {
      live.close()
      socket.current = null
    }
  }, [isRunning, serverId])

  if (server.isError || accessQuery.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error ?? accessQuery.error)}
      </p>
    )
  }

  if (!server.data || !accessQuery.data) {
    return (
      <p className="text-sm text-muted-foreground">{t("common.loading")}</p>
    )
  }

  const detail = server.data
  const account = session.data
  const canAdmin = account
    ? hasAnyPermission(account, [
        "server update",
        "server delete",
        "server power",
      ])
    : false
  const canManageBackups = account
    ? hasAnyPermission(account, ["backup list", "backup create"])
    : false
  const access = accessQuery.data
  const tabs = visibleServerTabs(access, {
    canAdmin,
    canUpdateServers: account ? hasPermission(account, "server update") : false,
    canManageBackups,
    canWebhooks: account ? hasPermission(account, "log list") : false,
  })

  return (
    <ServerAccessProvider access={access}>
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="text-xl font-semibold">{detail.name}</h1>
            <Badge variant={serverStatusTone(detail.status)}>
              {detail.status}
            </Badge>
            {detail.locked ? (
              <Badge variant="secondary">{t("servers.detail.locked")}</Badge>
            ) : null}
            {detail.rescue_enabled ? (
              <Badge variant="secondary">{t("servers.detail.rescue")}</Badge>
            ) : null}
            {detail.suspended ? (
              <Badge variant="destructive">
                {t("servers.detail.suspended")}
              </Badge>
            ) : null}
          </div>
          <div className="flex flex-wrap gap-2">
            {(
              [
                ["start", "control.start"],
                ["stop", "control.stop"],
                ["restart", "control.restart"],
                ["kill", "control.stop"],
              ] as const
            )
              .filter(([, permission]) => access.can(permission))
              .map(([action]) => (
                <Button
                  key={action}
                  variant={action === "kill" ? "destructive" : "outline"}
                  size="sm"
                  disabled={power.isPending}
                  onClick={() => power.mutate(action)}
                >
                  {t(`servers.detail.power.${action}`)}
                </Button>
              ))}
            {access.fullAccess ? (
              <Button
                variant="destructive"
                size="sm"
                disabled={remove.isPending}
                onClick={() => remove.mutate()}
              >
                {t("servers.detail.delete")}
              </Button>
            ) : null}
          </div>
        </div>

        {power.isError ? (
          <p role="alert" className="text-sm text-destructive">
            {errorMessage(power.error)}
          </p>
        ) : null}

        <Tabs defaultValue="overview">
          <TabsList className="flex-wrap">
            <TabsTrigger value="overview">
              {t("servers.detail.tab.overview")}
            </TabsTrigger>
            {tabs.has("console") ? (
              <TabsTrigger value="console">
                {t("servers.detail.tab.console")}
              </TabsTrigger>
            ) : null}
            {tabs.has("files") ? (
              <TabsTrigger value="files">
                {t("servers.detail.tab.files")}
              </TabsTrigger>
            ) : null}
            {tabs.has("lifecycle") ? (
              <TabsTrigger value="lifecycle">
                {t("servers.detail.tab.lifecycle")}
              </TabsTrigger>
            ) : null}
            {tabs.has("volumes") ? (
              <TabsTrigger value="volumes">
                {t("servers.detail.tab.volumes")}
              </TabsTrigger>
            ) : null}
            {tabs.has("backups") ? (
              <TabsTrigger value="backups">
                {t("servers.detail.tab.backups")}
              </TabsTrigger>
            ) : null}
            {tabs.has("firewall") ? (
              <TabsTrigger value="firewall">
                {t("servers.detail.tab.firewall")}
              </TabsTrigger>
            ) : null}
            {tabs.has("configuration") ? (
              <TabsTrigger value="configuration">
                {t("servers.detail.tab.configuration")}
              </TabsTrigger>
            ) : null}
            {tabs.has("containers") ? (
              <TabsTrigger value="containers">
                {t("servers.detail.tab.containers")}
              </TabsTrigger>
            ) : null}
            {tabs.has("tools") ? (
              <TabsTrigger value="tools">
                {t("servers.detail.tab.tools")}
              </TabsTrigger>
            ) : null}
            {tabs.has("console-settings") ? (
              <TabsTrigger value="console-settings">
                {t("servers.detail.tab.vnc")}
              </TabsTrigger>
            ) : null}
            {tabs.has("subusers") ? (
              <TabsTrigger value="subusers">
                {t("servers.detail.tab.subusers")}
              </TabsTrigger>
            ) : null}
            {tabs.has("schedules") ? (
              <TabsTrigger value="schedules">
                {t("servers.detail.tab.schedules")}
              </TabsTrigger>
            ) : null}
            {tabs.has("databases") ? (
              <TabsTrigger value="databases">
                {t("servers.detail.tab.databases")}
              </TabsTrigger>
            ) : null}
            {tabs.has("mounts") ? (
              <TabsTrigger value="mounts">
                {t("servers.detail.tab.mounts")}
              </TabsTrigger>
            ) : null}
            {tabs.has("allocations") ? (
              <TabsTrigger value="allocations">
                {t("servers.detail.tab.allocations")}
              </TabsTrigger>
            ) : null}
            {tabs.has("startup") ? (
              <TabsTrigger value="startup">
                {t("servers.detail.tab.startup")}
              </TabsTrigger>
            ) : null}
            <TabsTrigger value="notifications">
              {t("servers.detail.tab.notifications")}
            </TabsTrigger>
            {tabs.has("activity") ? (
              <TabsTrigger value="activity">
                {t("servers.detail.tab.activity")}
              </TabsTrigger>
            ) : null}
            {tabs.has("settings") ? (
              <TabsTrigger value="settings">
                {t("servers.detail.tab.settings")}
              </TabsTrigger>
            ) : null}
            {tabs.has("webhooks") ? (
              <TabsTrigger value="webhooks">
                {t("servers.detail.tab.webhooks")}
              </TabsTrigger>
            ) : null}
            {tabs.has("transfers") ? (
              <TabsTrigger value="transfers">
                {t("servers.detail.tab.transfers")}
              </TabsTrigger>
            ) : null}
            <TabsTrigger value="history">
              {t("servers.detail.tab.history")}
            </TabsTrigger>
            <RenderHook position="server-tabs" serverId={serverId} />
          </TabsList>

          <TabsContent value="overview" className="flex flex-col gap-4">
            <Card>
              <CardHeader>
                <CardTitle>{t("servers.detail.liveUsage")}</CardTitle>
              </CardHeader>
              <CardContent>
                <StatsChart readings={readings} />
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>{t("servers.detail.specification")}</CardTitle>
              </CardHeader>
              <CardContent className="grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
                <p>
                  <span className="text-muted-foreground">
                    {t("common.kind")}
                  </span>{" "}
                  {detail.kind}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("common.cores")}
                  </span>{" "}
                  {detail.cores}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("common.memory")}
                  </span>{" "}
                  {detail.memory_mb} MB
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.disk")}
                  </span>{" "}
                  {detail.disk_gb} GB
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("common.hostname")}
                  </span>{" "}
                  {detail.hostname ?? t("common.none")}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("common.image")}
                  </span>{" "}
                  {detail.image}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("common.tags")}
                  </span>{" "}
                  {detail.tags.length === 0
                    ? t("common.none")
                    : detail.tags.join(", ")}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.notes")}
                  </span>{" "}
                  {detail.notes === "" ? t("common.none") : detail.notes}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.owner")}
                  </span>{" "}
                  {detail.owner_type} {detail.owner_id}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.organization")}
                  </span>{" "}
                  {detail.organization_id ?? t("common.none")}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.bandwidth")}
                  </span>{" "}
                  {detail.bandwidth_used_bytes} /{" "}
                  {detail.bandwidth_limit_gb === 0
                    ? t("common.unlimited")
                    : `${detail.bandwidth_limit_gb} GB`}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.reinstalls")}
                  </span>{" "}
                  {detail.reinstall_count} /{" "}
                  {detail.reinstall_limit === 0
                    ? t("common.unlimited")
                    : detail.reinstall_limit}
                </p>
                <p>
                  <span className="text-muted-foreground">
                    {t("servers.detail.addresses")}
                  </span>{" "}
                  {(addresses.data ?? []).length === 0
                    ? t("common.none")
                    : (addresses.data ?? [])
                        .map((address) => address.address)
                        .join(", ")}
                </p>
              </CardContent>
            </Card>
          </TabsContent>

          <TabsContent value="console">
            <Card>
              <CardHeader>
                <CardTitle>{t("servers.detail.tab.console")}</CardTitle>
              </CardHeader>
              <CardContent className="flex flex-col gap-3">
                <Console
                  serverId={serverId}
                  kind={detail.kind}
                  running={isRunning}
                />
                <RenderHook position="console-widgets" serverId={serverId} />
              </CardContent>
            </Card>
          </TabsContent>

          <TabsContent value="lifecycle">
            <LifecycleTab server={detail} canAdmin={canAdmin} />
          </TabsContent>

          <TabsContent value="volumes">
            <VolumesTab server={detail} />
          </TabsContent>

          {tabs.has("backups") ? (
            <TabsContent value="backups">
              <BackupsTab server={detail} />
            </TabsContent>
          ) : null}

          <TabsContent value="firewall">
            <FirewallTab server={detail} />
          </TabsContent>

          <TabsContent value="configuration">
            <ConfigurationTab server={detail} />
          </TabsContent>

          <TabsContent value="containers">
            <ContainersTab server={detail} />
          </TabsContent>

          <TabsContent value="files">
            <FilesTab server={detail} />
          </TabsContent>

          <TabsContent value="tools">
            <ToolsTab server={detail} />
          </TabsContent>

          <TabsContent value="console-settings">
            <ConsoleSettingsTab server={detail} />
          </TabsContent>

          <TabsContent value="subusers">
            <SubusersTab server={detail} />
          </TabsContent>

          <TabsContent value="schedules">
            <SchedulesTab server={detail} />
          </TabsContent>

          <TabsContent value="databases">
            <DatabasesTab server={detail} />
          </TabsContent>

          <TabsContent value="mounts">
            <MountsTab server={detail} />
          </TabsContent>

          <TabsContent value="startup">
            <StartupTab server={detail} />
          </TabsContent>

          <TabsContent value="notifications">
            <NotificationsTab server={detail} />
          </TabsContent>

          <TabsContent value="activity">
            <ActivityTab server={detail} />
          </TabsContent>

          {tabs.has("transfers") ? (
            <TabsContent value="transfers">
              <TransfersTab server={detail} />
            </TabsContent>
          ) : null}

          {tabs.has("allocations") ? (
            <TabsContent value="allocations">
              <AllocationsTab server={detail} />
            </TabsContent>
          ) : null}

          {tabs.has("settings") ? (
            <TabsContent value="settings">
              <SettingsTab server={detail} />
            </TabsContent>
          ) : null}

          {tabs.has("webhooks") ? (
            <TabsContent value="webhooks">
              <WebhooksTab server={detail} />
            </TabsContent>
          ) : null}

          <TabsContent value="history">
            <Card>
              <CardHeader>
                <CardTitle>{t("servers.detail.tab.history")}</CardTitle>
              </CardHeader>
              <CardContent className="flex flex-col gap-1 text-sm">
                {(history.data ?? []).length === 0 ? (
                  <p className="text-muted-foreground">{t("common.empty")}</p>
                ) : (
                  (history.data ?? []).map((record, index) => (
                    // A power record has no id of its own; the pair of action and
                    // position is what tells two requests for the same action
                    // apart in this read-only list.
                    // biome-ignore lint/suspicious/noArrayIndexKey: the record carries no id
                    <p key={`${record.action}-${index}`}>
                      {record.action} · {record.status}
                    </p>
                  ))
                )}
              </CardContent>
            </Card>
          </TabsContent>
        </Tabs>
      </div>
    </ServerAccessProvider>
  )
}
