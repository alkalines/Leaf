import { useQuery } from "@tanstack/react-query"
import { createFileRoute, Link } from "@tanstack/react-router"
import { listServers } from "@/client"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { keys, toApiError } from "@/lib/api"

export const Route = createFileRoute("/_app/")({
  component: Dashboard,
})

function Dashboard() {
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

  const items = servers.data ?? []
  const running = items.filter((server) => server.status === "running").length
  const failing = items.filter((server) => server.status === "error").length

  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">Dashboard</h1>

      <div className="grid gap-3 sm:grid-cols-3">
        <Card>
          <CardHeader>
            <CardDescription>Servers</CardDescription>
            <CardTitle className="text-2xl">{items.length}</CardTitle>
          </CardHeader>
        </Card>
        <Card>
          <CardHeader>
            <CardDescription>Running</CardDescription>
            <CardTitle className="text-2xl">{running}</CardTitle>
          </CardHeader>
        </Card>
        <Card>
          <CardHeader>
            <CardDescription>Failing</CardDescription>
            <CardTitle className="text-2xl">{failing}</CardTitle>
          </CardHeader>
        </Card>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>Recent servers</CardTitle>
          <CardDescription>
            Open one to power it or attach a console.
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-2">
          {items.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              No servers yet.{" "}
              <Link to="/servers" className="underline underline-offset-4">
                Create one
              </Link>
              .
            </p>
          ) : (
            items.slice(0, 5).map((server) => (
              <Link
                key={server.id}
                to="/servers/$serverId"
                params={{ serverId: server.id }}
                className="flex items-center justify-between rounded-md px-2 py-1.5 text-sm hover:bg-muted"
              >
                <span>{server.name}</span>
                <Badge variant={serverStatusTone(server.status)}>
                  {server.status}
                </Badge>
              </Link>
            ))
          )}
        </CardContent>
      </Card>
    </div>
  )
}
