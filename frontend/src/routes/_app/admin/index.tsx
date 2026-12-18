import { useQuery } from "@tanstack/react-query"
import { createFileRoute } from "@tanstack/react-router"
import { Bell, BellRing, Cpu, Server, TriangleAlert } from "lucide-react"
import { adminListServers, listAlerts, listNodes, listNotices } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminAccess } from "@/components/admin/guard"
import { hasPermission } from "@/components/admin/permissions"
import { StatCard } from "@/components/interface/primitives"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/admin/")({
  beforeLoad: async ({ context }) => {
    await requireAdminAccess(context.queryClient)
  },
  component: AdminOverview,
})

function AdminOverview() {
  const { t } = useTranslation()
  const session = useSession()
  const account = session.data
  const canListServers = account ? hasPermission(account, "server list") : false
  const canListNodes = account ? hasPermission(account, "node list") : false
  const canViewMonitoring = account
    ? hasPermission(account, "monitoring view")
    : false

  const servers = useQuery({
    queryKey: ["admin", "servers", "overview"],
    enabled: canListServers,
    queryFn: async () => {
      try {
        const { data } = await adminListServers({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const nodes = useQuery({
    queryKey: keys.nodes,
    enabled: canListNodes,
    queryFn: async () => {
      try {
        const { data } = await listNodes({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const alerts = useQuery({
    queryKey: ["operations", "alerts"],
    enabled: canViewMonitoring,
    queryFn: async () => {
      try {
        const { data } = await listAlerts({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const notices = useQuery({
    queryKey: keys.resource("notices"),
    queryFn: async () => {
      try {
        const { data } = await listNotices({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const serverList = servers.data ?? []
  const serverErrors = serverList.filter(
    (server) => server.status === "error",
  ).length
  const serverUp = serverList.filter(
    (server) => server.status === "running",
  ).length
  const nodeList = nodes.data ?? []
  const nodesOnline = nodeList.filter((node) => node.status === "online").length
  const alertList = alerts.data ?? []
  const activeAlerts = alertList.filter((alert) => alert.active).length
  const noticeList = notices.data ?? []
  const activeNotices = noticeList.filter((notice) => notice.active).length

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title={t("admin.overview.title")}
        description={t("admin.overview.description")}
      />

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
        {canListServers ? (
          <>
            <StatCard
              label={t("dashboard.serversUp")}
              value={serverUp}
              hint={t("dashboard.total", { count: serverList.length })}
              icon={Server}
              tone="success"
            />
            <StatCard
              label={t("dashboard.errors")}
              value={serverErrors}
              hint={t("dashboard.errorHint")}
              icon={TriangleAlert}
              tone="destructive"
            />
          </>
        ) : null}
        {canListNodes ? (
          <StatCard
            label={t("admin.overview.nodesOnline")}
            value={nodesOnline}
            hint={t("dashboard.total", { count: nodeList.length })}
            icon={Cpu}
            tone="info"
          />
        ) : null}
        {canViewMonitoring ? (
          <StatCard
            label={t("admin.overview.activeAlerts")}
            value={activeAlerts}
            hint={t("dashboard.total", { count: alertList.length })}
            icon={BellRing}
            tone="warning"
          />
        ) : null}
        <StatCard
          label={t("dashboard.notifications")}
          value={activeNotices}
          hint={t("dashboard.notices", { count: noticeList.length })}
          icon={Bell}
          tone="accent"
        />
      </div>
    </div>
  )
}
