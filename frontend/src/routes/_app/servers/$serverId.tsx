import { useMutation, useQueryClient } from "@tanstack/react-query"
import { createFileRoute, Outlet, useNavigate } from "@tanstack/react-router"
import { removeServer, requestPower } from "@/client"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { useServer } from "@/features/servers/detail/server"
import { errorMessage } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"

export const Route = createFileRoute("/_app/servers/$serverId")({
  component: ServerLayout,
})

function ServerLayout() {
  const { serverId } = Route.useParams()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const server = useServer(serverId)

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
    },
  })

  const remove = useMutation({
    mutationFn: async () => {
      await removeServer({ path: { id: serverId }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.servers })
      void navigate({
        to: server.data?.kind === "vm" ? "/servers/vms" : "/servers/containers",
      })
    },
  })

  if (server.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error)}
      </p>
    )
  }

  if (!server.data) {
    return <p className="text-sm text-muted-foreground">Loading</p>
  }

  const detail = server.data

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-3">
          <h1 className="text-xl font-semibold">{detail.name}</h1>
          <Badge variant={serverStatusTone(detail.status)}>
            {detail.status}
          </Badge>
          {detail.locked ? <Badge variant="secondary">locked</Badge> : null}
          {detail.rescue_enabled ? (
            <Badge variant="secondary">rescue</Badge>
          ) : null}
          {detail.suspended ? (
            <Badge variant="destructive">suspended</Badge>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          {(["start", "stop", "restart", "kill"] as const).map((action) => (
            <Button
              key={action}
              variant={action === "kill" ? "destructive" : "outline"}
              size="sm"
              disabled={power.isPending}
              onClick={() => power.mutate(action)}
            >
              {action}
            </Button>
          ))}
          <Button
            variant="destructive"
            size="sm"
            disabled={remove.isPending}
            onClick={() => remove.mutate()}
          >
            Delete
          </Button>
        </div>
      </div>

      {power.isError ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(power.error)}
        </p>
      ) : null}

      <Outlet />
    </div>
  )
}
