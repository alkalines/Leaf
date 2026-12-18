import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute, Link } from "@tanstack/react-router"
import { Bell, CirclePlay, Server, Square, TriangleAlert } from "lucide-react"
import { dismissNotice, listNotices, listServers } from "@/client"
import {
  EmptyState,
  PageHeader,
  StatCard,
  Surface,
} from "@/components/interface/primitives"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/")({
  component: Dashboard,
})

function Dashboard() {
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const dismiss = useMutation({
    mutationFn: async (id: string) => {
      await dismissNotice({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.resource("notices") })
    },
  })
  const servers = useQuery({
    queryKey: keys.servers,
    queryFn: async () => {
      try {
        const { data } = await listServers({ throwOnError: true })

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

  const items = servers.data ?? []
  const running = items.filter((server) => server.status === "running").length
  const failing = items.filter((server) => server.status === "error").length
  const stopped = items.filter((server) => server.status === "stopped").length
  const activeNoticeItems = (notices.data ?? []).filter(
    (notice) => notice.active,
  )
  const activeNotices = activeNoticeItems.length

  return (
    <div className="flex flex-col gap-6">
      <PageHeader
        title={t("dashboard.title")}
        description={t("dashboard.description")}
      />

      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard
          label={t("dashboard.serversUp")}
          value={running}
          hint={t("dashboard.total", { count: items.length })}
          icon={CirclePlay}
          tone="success"
        />
        <StatCard
          label={t("dashboard.errors")}
          value={failing}
          hint={t("dashboard.errorHint")}
          icon={TriangleAlert}
          tone="destructive"
        />
        <StatCard
          label={t("dashboard.stopped")}
          value={stopped}
          hint={t("dashboard.stoppedHint")}
          icon={Square}
          tone="neutral"
        />
        <StatCard
          label={t("dashboard.notifications")}
          value={activeNotices}
          hint={t("dashboard.notices", { count: notices.data?.length ?? 0 })}
          icon={Bell}
          tone="info"
        />
      </div>

      {activeNoticeItems.length > 0 ? (
        <Surface className="flex flex-col gap-3 p-4">
          <h2 className="text-sm font-medium">{t("dashboard.noticesTitle")}</h2>
          <div className="flex flex-col divide-y rounded-lg border">
            {activeNoticeItems.map((notice) => (
              <div
                key={notice.id}
                className="flex flex-wrap items-start justify-between gap-3 px-3 py-2.5"
              >
                <div className="flex min-w-0 flex-col gap-1">
                  <p className="font-medium">{notice.title}</p>
                  <p className="text-sm text-muted-foreground">{notice.body}</p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={dismiss.isPending}
                  onClick={() => dismiss.mutate(notice.id)}
                >
                  {t("dashboard.noticeDismiss")}
                </Button>
              </div>
            ))}
          </div>
        </Surface>
      ) : null}

      <Surface className="flex flex-col gap-4 p-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="flex flex-col gap-1">
            <h2 className="text-sm font-medium">
              {t("dashboard.recentServers")}
            </h2>
            <p className="text-sm text-muted-foreground">
              {t("dashboard.recentDescription")}
            </p>
          </div>
          <Button variant="outline" size="sm" asChild>
            <Link to="/servers">{t("dashboard.viewServers")}</Link>
          </Button>
        </div>

        {items.length === 0 ? (
          <EmptyState
            icon={Server}
            title={t("dashboard.emptyTitle")}
            description={t("dashboard.emptyDescription")}
            action={
              <Button size="sm" asChild>
                <Link to="/servers">{t("dashboard.createServer")}</Link>
              </Button>
            }
          />
        ) : (
          <div className="flex flex-col divide-y rounded-lg border">
            {items.slice(0, 5).map((server) => (
              <Link
                key={server.id}
                to="/servers/$serverId"
                params={{ serverId: server.id }}
                className="flex items-center justify-between gap-3 px-3 py-2.5 text-sm transition-colors hover:bg-muted"
              >
                <span className="truncate font-medium">{server.name}</span>
                <Badge variant={serverStatusTone(server.status)}>
                  {server.status}
                </Badge>
              </Link>
            ))}
          </div>
        )}
      </Surface>
    </div>
  )
}
