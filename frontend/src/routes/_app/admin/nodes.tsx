import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import { listNodes, registerNode, removeNode, updateNode } from "@/client"
import { Badge, nodeStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { requireAdminResource } from "@/features/sessions/guard"
import { errorMessage } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { formatAge } from "@/lib/time"

export const Route = createFileRoute("/_app/admin/nodes")({
  beforeLoad: async ({ context }) => {
    await requireAdminResource(context.queryClient, "nodes")
  },
  component: NodesScreen,
})

function NodesScreen() {
  const queryClient = useQueryClient()
  const [name, setName] = useState("")
  const [hostname, setHostname] = useState("")
  const [port, setPort] = useState("7171")
  const [location, setLocation] = useState("")

  const nodes = useQuery({
    queryKey: keys.nodes,
    queryFn: async () => {
      try {
        const { data } = await listNodes({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
    // A node turns online when the worker's heartbeat reaches it, which is not
    // an action on this page, so the list keeps asking until every node has
    // reported.
    refetchInterval: (query) =>
      (query.state.data ?? []).some((node) => node.status !== "online")
        ? 1_000
        : false,
  })

  const register = useMutation({
    mutationFn: async () => {
      const { data } = await registerNode({
        body: {
          name,
          hostname,
          port: Number(port),
          location,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setName("")
      setHostname("")
      setLocation("")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const setStatus = useMutation({
    mutationFn: async (input: { id: string; status: string }) => {
      await updateNode({
        path: { id: input.id },
        body: { status: input.status },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeNode({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const failure =
    nodes.error ?? register.error ?? setStatus.error ?? remove.error

  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">Nodes</h1>

      <form
        className="grid gap-3 rounded-xl border p-3 sm:grid-cols-5"
        onSubmit={(event) => {
          event.preventDefault()
          register.mutate()
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-name">Name</Label>
          <Input
            id="node-name"
            required
            value={name}
            onChange={(event) => setName(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-hostname">Hostname</Label>
          <Input
            id="node-hostname"
            required
            value={hostname}
            onChange={(event) => setHostname(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-port">Port</Label>
          <Input
            id="node-port"
            type="number"
            required
            value={port}
            onChange={(event) => setPort(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-location">Location</Label>
          <Input
            id="node-location"
            required
            value={location}
            onChange={(event) => setLocation(event.target.value)}
          />
        </div>
        <div className="flex items-end">
          <Button type="submit" disabled={register.isPending}>
            {register.isPending ? "Registering" : "Register node"}
          </Button>
        </div>
      </form>

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Name</TableHead>
            <TableHead>Address</TableHead>
            <TableHead>Location</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Last seen</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {(nodes.data ?? []).map((node) => (
            <TableRow key={node.id}>
              <TableCell className="font-medium">{node.name}</TableCell>
              <TableCell>
                {node.hostname}:{node.port}
              </TableCell>
              <TableCell>{node.location}</TableCell>
              <TableCell>
                <Badge tone={nodeStatusTone(node.status)}>{node.status}</Badge>
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatAge(node.last_seen)}
              </TableCell>
              <TableCell className="flex gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  disabled={setStatus.isPending}
                  onClick={() =>
                    setStatus.mutate({
                      id: node.id,
                      status:
                        node.status === "maintenance"
                          ? "offline"
                          : "maintenance",
                    })
                  }
                >
                  {node.status === "maintenance" ? "Resume" : "Maintenance"}
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(node.id)}
                >
                  Remove
                </Button>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}
