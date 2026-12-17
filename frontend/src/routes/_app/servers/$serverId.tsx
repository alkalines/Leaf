import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute, useNavigate } from "@tanstack/react-router"
import { useEffect, useRef, useState } from "react"
import {
  getServer,
  listPowerActions,
  removeServer,
  requestPower,
} from "@/client"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { Console } from "@/features/servers/console"
import { StatsChart } from "@/features/servers/stats-chart"
import { errorMessage } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { connect, socketUrl } from "@/lib/socket"

export const Route = createFileRoute("/_app/servers/$serverId")({
  component: ServerDetail,
})

function ServerDetail() {
  const { serverId } = Route.useParams()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [readings, setReadings] = useState<{ cpu: number; memory: number }[]>(
    [],
  )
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

        return data ?? []
      } catch (error) {
        throw toApiError(error)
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
          }

          setReadings((previous) =>
            [
              ...previous,
              { cpu: reading.cpu_centi / 100, memory: reading.memory_used_mb },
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
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-xl font-semibold">{detail.name}</h1>
          <Badge variant={serverStatusTone(detail.status)}>
            {detail.status}
          </Badge>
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

      <Tabs defaultValue="overview">
        <TabsList>
          <TabsTrigger value="overview">Overview</TabsTrigger>
          <TabsTrigger value="console">Console</TabsTrigger>
          <TabsTrigger value="history">Power history</TabsTrigger>
        </TabsList>

        <TabsContent value="overview" className="flex flex-col gap-4">
          <Card>
            <CardHeader>
              <CardTitle>Live usage</CardTitle>
            </CardHeader>
            <CardContent>
              <StatsChart readings={readings} />
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Specification</CardTitle>
            </CardHeader>
            <CardContent className="grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
              <p>
                <span className="text-muted-foreground">Kind</span>{" "}
                {detail.kind}
              </p>
              <p>
                <span className="text-muted-foreground">Cores</span>{" "}
                {detail.cores}
              </p>
              <p>
                <span className="text-muted-foreground">Memory</span>{" "}
                {detail.memory_mb} MB
              </p>
              <p>
                <span className="text-muted-foreground">Disk</span>{" "}
                {detail.disk_gb} GB
              </p>
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="console">
          <Card>
            <CardHeader>
              <CardTitle>Console</CardTitle>
            </CardHeader>
            <CardContent>
              <Console
                serverId={serverId}
                kind={detail.kind}
                running={isRunning}
              />
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="history">
          <Card>
            <CardHeader>
              <CardTitle>Power history</CardTitle>
            </CardHeader>
            <CardContent className="flex flex-col gap-1 text-sm">
              {(history.data ?? []).length === 0 ? (
                <p className="text-muted-foreground">Nothing yet.</p>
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
  )
}
