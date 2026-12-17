import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute, Link } from "@tanstack/react-router"
import { useEffect, useState } from "react"
import { createServer, listPlacement, listServers } from "@/client"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { errorMessage } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"

export const Route = createFileRoute("/_app/servers/")({
  component: ServersScreen,
})

function ServersScreen() {
  const queryClient = useQueryClient()
  const [open, setOpen] = useState(false)
  const [name, setName] = useState("")
  const [kind, setKind] = useState("container")
  const [nodeId, setNodeId] = useState("")
  const [cores, setCores] = useState("2")
  const [memory, setMemory] = useState("1024")
  const [disk, setDisk] = useState("10")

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
    // A new server moves provisioning → running on the worker, so the list
    // keeps asking until it settles instead of showing a stale state.
    refetchInterval: (query) =>
      (query.state.data ?? []).some(
        (server) =>
          server.status === "provisioning" || server.status === "deleting",
      )
        ? 1_000
        : false,
  })

  // The placement read is open to any session and carries no node address, so a
  // regular user can choose where their server goes without administering the
  // nodes.
  const nodes = useQuery({
    queryKey: keys.placement,
    queryFn: async () => {
      try {
        const { data } = await listPlacement({ throwOnError: true })

        return data ?? []
      } catch {
        return []
      }
    },
    refetchInterval: (query) =>
      (query.state.data ?? []).some((node) => node.status !== "online")
        ? 1_000
        : false,
  })

  const create = useMutation({
    mutationFn: async () => {
      const { data } = await createServer({
        body: {
          node_id: nodeId,
          name,
          kind,
          cores: Number(cores),
          memory_mb: Number(memory),
          disk_gb: Number(disk),
          image: kind === "game" ? "pelican:vanilla" : "images:alpine/3.22",
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setOpen(false)
      setName("")
      void queryClient.invalidateQueries({ queryKey: keys.servers })
    },
  })

  const online = (nodes.data ?? []).filter((node) => node.status === "online")

  // The dialog starts on the only online node instead of making the user open a
  // list of one. A node that is gone (a reset database, a removed node) is
  // dropped too, so the create never names an id the panel no longer knows.
  useEffect(() => {
    if (nodeId === "" && online.length === 1) {
      setNodeId(online[0].id)

      return
    }

    if (nodeId !== "" && !online.some((node) => node.id === nodeId)) {
      setNodeId(online.length === 1 ? online[0].id : "")
    }
  }, [nodeId, online])

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-xl font-semibold">Servers</h1>
        <Dialog open={open} onOpenChange={setOpen}>
          <DialogTrigger asChild>
            <Button disabled={online.length === 0}>New server</Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>New server</DialogTitle>
              <DialogDescription>
                It is created on the node you pick and provisioned by the
                worker.
              </DialogDescription>
            </DialogHeader>

            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                create.mutate()
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="name">Name</Label>
                <Input
                  id="name"
                  required
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="kind">Kind</Label>
                <Select value={kind} onValueChange={setKind}>
                  <SelectTrigger id="kind" className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="container">Container</SelectItem>
                    <SelectItem value="vm">Virtual machine</SelectItem>
                    <SelectItem value="game">Game server</SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="node">Node</Label>
                <Select
                  value={nodeId === "" ? undefined : nodeId}
                  onValueChange={setNodeId}
                >
                  <SelectTrigger id="node" className="w-full">
                    <SelectValue placeholder="Pick a node" />
                  </SelectTrigger>
                  <SelectContent>
                    {online.map((node) => (
                      <SelectItem key={node.id} value={node.id}>
                        {node.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <div className="grid grid-cols-3 gap-3">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="cores">Cores</Label>
                  <Input
                    id="cores"
                    type="number"
                    min="1"
                    value={cores}
                    onChange={(event) => setCores(event.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="memory">Memory MB</Label>
                  <Input
                    id="memory"
                    type="number"
                    min="128"
                    value={memory}
                    onChange={(event) => setMemory(event.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="disk">Disk GB</Label>
                  <Input
                    id="disk"
                    type="number"
                    min="1"
                    value={disk}
                    onChange={(event) => setDisk(event.target.value)}
                  />
                </div>
              </div>

              {create.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(create.error)}
                </p>
              ) : null}

              <DialogFooter>
                <Button
                  type="submit"
                  disabled={create.isPending || nodeId === ""}
                >
                  {create.isPending ? "Creating" : "Create"}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        </Dialog>
      </div>

      {online.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          No node is online. An administrator has to register one and wait for
          its heartbeat.
        </p>
      ) : null}

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Name</TableHead>
            <TableHead>Kind</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Cores</TableHead>
            <TableHead>Memory</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {(servers.data ?? []).map((server) => (
            <TableRow key={server.id}>
              <TableCell className="font-medium">{server.name}</TableCell>
              <TableCell>{server.kind}</TableCell>
              <TableCell>
                <Badge variant={serverStatusTone(server.status)}>
                  {server.status}
                </Badge>
              </TableCell>
              <TableCell>{server.cores}</TableCell>
              <TableCell>{server.memory_mb} MB</TableCell>
              <TableCell>
                <Link
                  to="/servers/$serverId"
                  params={{ serverId: server.id }}
                  className="text-sm underline underline-offset-4"
                >
                  Open
                </Link>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}
