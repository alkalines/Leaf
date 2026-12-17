import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute, Link } from "@tanstack/react-router"
import { useEffect, useState } from "react"
import {
  attachVpcServer,
  createServer,
  listIsos,
  listPlacement,
  listServers,
  listTemplates,
  listVpcs,
  listVpsPlans,
} from "@/client"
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
import { Select, SelectItem } from "@/components/ui/select"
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
  const [templateId, setTemplateId] = useState("")
  const [isoId, setIsoId] = useState("")
  const [planId, setPlanId] = useState("")
  const [ipv6, setIpv6] = useState("no")
  const [vpcId, setVpcId] = useState("")
  const [tagFilter, setTagFilter] = useState("")
  const [kindFilter, setKindFilter] = useState("")
  const [stateFilter, setStateFilter] = useState("")

  const filters = {
    ...(tagFilter === "" ? {} : { tag: tagFilter }),
    ...(kindFilter === "" ? {} : { kind: kindFilter }),
    ...(stateFilter === "" ? {} : { state: stateFilter }),
  }

  const servers = useQuery({
    queryKey: [...keys.servers, filters],
    queryFn: async () => {
      try {
        const { data } = await listServers({
          query: filters,
          throwOnError: true,
        })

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

  const templates = useQuery({
    queryKey: keys.resource("templates"),
    queryFn: async () => {
      try {
        const { data } = await listTemplates({ throwOnError: true })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })

  const isos = useQuery({
    queryKey: keys.resource("isos"),
    queryFn: async () => {
      try {
        const { data } = await listIsos({ throwOnError: true })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })

  const plans = useQuery({
    queryKey: keys.resource("vps-plans"),
    queryFn: async () => {
      try {
        const { data } = await listVpsPlans({ throwOnError: true })

        return (data?.data ?? []).filter((plan) => plan.enabled)
      } catch {
        return []
      }
    },
  })

  const vpcs = useQuery({
    queryKey: keys.resource("vpcs"),
    queryFn: async () => {
      try {
        const { data } = await listVpcs({ throwOnError: true })

        return data?.data ?? []
      } catch {
        return []
      }
    },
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
          ...(templateId === "" ? {} : { template_id: templateId }),
          ...(isoId === "" ? {} : { iso_id: isoId }),
          ...(planId === "" ? {} : { plan_id: planId }),
          ...(ipv6 === "yes" ? { ipv6: true } : {}),
        },
        throwOnError: true,
      })

      if (vpcId !== "" && data !== undefined) {
        await attachVpcServer({
          path: { id: vpcId },
          body: { server_id: data.id },
          throwOnError: true,
        })
      }

      return data
    },
    onSuccess: () => {
      setOpen(false)
      setName("")
      setTemplateId("")
      setIsoId("")
      setPlanId("")
      setIpv6("no")
      setVpcId("")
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

  // A plan fixes the resources, so the manual fields are hidden while one is
  // chosen: the panel applies the plan's values and refuses a conflicting spec.
  const planChosen = planId !== ""

  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center justify-between">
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
                <Select
                  id="kind"
                  value={kind}
                  onChange={(event) => setKind(event.target.value)}
                >
                  <SelectItem value="container">Container</SelectItem>
                  <SelectItem value="vm">Virtual machine</SelectItem>
                  <SelectItem value="game">Game server</SelectItem>
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="node">Node</Label>
                <Select
                  id="node"
                  value={nodeId}
                  onChange={(event) => setNodeId(event.target.value)}
                >
                  <SelectItem value="">Pick a node</SelectItem>
                  {online.map((node) => (
                    <SelectItem key={node.id} value={node.id}>
                      {node.name}
                    </SelectItem>
                  ))}
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="template">Template</Label>
                <Select
                  id="template"
                  value={templateId}
                  onChange={(event) => setTemplateId(event.target.value)}
                >
                  <SelectItem value="">None</SelectItem>
                  {(templates.data ?? [])
                    .filter((template) => template.enabled)
                    .map((template) => (
                      <SelectItem key={template.id} value={template.id}>
                        {template.name}
                      </SelectItem>
                    ))}
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="iso">ISO</Label>
                <Select
                  id="iso"
                  value={isoId}
                  onChange={(event) => setIsoId(event.target.value)}
                >
                  <SelectItem value="">None</SelectItem>
                  {(isos.data ?? []).map((iso) => (
                    <SelectItem key={iso.id} value={iso.id}>
                      {iso.name}
                    </SelectItem>
                  ))}
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="plan">Plan</Label>
                <Select
                  id="plan"
                  value={planId}
                  onChange={(event) => setPlanId(event.target.value)}
                >
                  <SelectItem value="">None</SelectItem>
                  {(plans.data ?? []).map((plan) => (
                    <SelectItem key={plan.id} value={plan.id}>
                      {plan.name}
                    </SelectItem>
                  ))}
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="vpc">VPC</Label>
                <Select
                  id="vpc"
                  value={vpcId}
                  onChange={(event) => setVpcId(event.target.value)}
                >
                  <SelectItem value="">None</SelectItem>
                  {(vpcs.data ?? []).map((vpc) => (
                    <SelectItem key={vpc.id} value={vpc.id}>
                      {vpc.name}
                    </SelectItem>
                  ))}
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="ipv6">IPv6</Label>
                <Select
                  id="ipv6"
                  value={ipv6}
                  onChange={(event) => setIpv6(event.target.value)}
                >
                  <SelectItem value="no">No</SelectItem>
                  <SelectItem value="yes">Yes</SelectItem>
                </Select>
              </div>
              {planChosen ? null : (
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
              )}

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

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="filter-tag">Tag</Label>
          <Input
            id="filter-tag"
            placeholder="Any tag"
            value={tagFilter}
            onChange={(event) => setTagFilter(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="filter-kind">Kind</Label>
          <Select
            id="filter-kind"
            value={kindFilter}
            onChange={(event) => setKindFilter(event.target.value)}
          >
            <SelectItem value="">Any kind</SelectItem>
            <SelectItem value="container">Container</SelectItem>
            <SelectItem value="vm">Virtual machine</SelectItem>
            <SelectItem value="game">Game server</SelectItem>
          </Select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="filter-state">State</Label>
          <Select
            id="filter-state"
            value={stateFilter}
            onChange={(event) => setStateFilter(event.target.value)}
          >
            <SelectItem value="">Any state</SelectItem>
            {[
              "provisioning",
              "running",
              "stopped",
              "error",
              "deleting",
              "rebuilding",
              "cloning",
              "migrating",
              "resizing",
              "rescuing",
              "restoring_backup",
            ].map((state) => (
              <SelectItem key={state} value={state}>
                {state}
              </SelectItem>
            ))}
          </Select>
        </div>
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
                <Badge tone={serverStatusTone(server.status)}>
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
