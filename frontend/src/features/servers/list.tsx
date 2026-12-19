import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { ExternalLink, Plus } from "lucide-react"
import { useEffect, useState } from "react"
import {
  attachVpcServer,
  createServer,
  listIsos,
  listPlacement,
  listTemplates,
  listVpcs,
  listVpsPlans,
  type ServerView,
} from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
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
import { SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { errorMessage } from "@/features/sessions/hooks"
import { useOrganizations } from "@/features/settings/hooks"
import { keys } from "@/lib/api"

const SERVER_STATES = [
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
]

const serverColumns: ColumnDef<DataGridFeatures, ServerView>[] = [
  {
    accessorKey: "name",
    id: "name",
    header: ({ column }) => (
      <DataGridColumnHeader title="Name" column={column} visibility />
    ),
    cell: ({ row }) => <span className="font-medium">{row.original.name}</span>,
  },
  {
    id: "status",
    header: ({ column }) => (
      <DataGridColumnHeader title="Status" column={column} visibility />
    ),
    cell: ({ row }) => (
      <Badge variant={serverStatusTone(row.original.status)}>
        {row.original.status}
      </Badge>
    ),
  },
  {
    accessorKey: "cores",
    id: "cores",
    header: ({ column }) => (
      <DataGridColumnHeader title="Cores" column={column} visibility />
    ),
    cell: ({ row }) => row.original.cores,
  },
  {
    accessorKey: "memory_mb",
    id: "memory",
    header: ({ column }) => (
      <DataGridColumnHeader title="Memory" column={column} visibility />
    ),
    cell: ({ row }) => `${row.original.memory_mb} MB`,
  },
]

type ServerKind = "vm" | "container"

const titles: Record<ServerKind, string> = {
  vm: "Virtual machines",
  container: "Containers",
}

/// One kind's server list: the query and the creation dialog both fix the
/// kind, so there is no kind column or filter.
export function ServersList({ kind }: { kind: ServerKind }) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [open, setOpen] = useState(false)
  const [name, setName] = useState("")
  const [hostname, setHostname] = useState("")
  const [organizationId, setOrganizationId] = useState("")
  const [nodeId, setNodeId] = useState("")
  const [cores, setCores] = useState("2")
  const [memory, setMemory] = useState("1024")
  const [disk, setDisk] = useState("10")
  const [templateId, setTemplateId] = useState("")
  const [isoId, setIsoId] = useState("")
  const [planId, setPlanId] = useState("")
  const [ipv6, setIpv6] = useState("no")
  const [vpcId, setVpcId] = useState("")
  const organizations = useOrganizations()

  // The placement read is open to any session and carries no node address, so a
  // regular user can choose where their server goes without administering the
  // nodes.
  const nodes = useQuery({
    queryKey: keys.placement,
    queryFn: async () => {
      try {
        const { data } = await listPlacement({ throwOnError: true })

        return data?.data ?? []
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
          image: "images:alpine/3.22",
          ...(hostname === "" ? {} : { hostname }),
          ...(organizationId === "" ? {} : { organization_id: organizationId }),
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
      setHostname("")
      setOrganizationId("")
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
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>New server</DialogTitle>
            <DialogDescription>
              It is created on the node you pick and provisioned by the worker.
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
              <Label htmlFor="hostname">Hostname</Label>
              <Input
                id="hostname"
                value={hostname}
                onChange={(event) => setHostname(event.target.value)}
              />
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
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="organization">Owner</Label>
              <SelectInput
                id="organization"
                value={organizationId}
                onChange={setOrganizationId}
              >
                <SelectOption value="">Personal</SelectOption>
                {(organizations.data ?? []).map((organization) => (
                  <SelectOption key={organization.id} value={organization.id}>
                    {organization.name}
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="template">Template</Label>
              <SelectInput
                id="template"
                value={templateId}
                onChange={setTemplateId}
              >
                <SelectOption value="">None</SelectOption>
                {(templates.data ?? [])
                  .filter((template) => template.enabled)
                  .map((template) => (
                    <SelectOption key={template.id} value={template.id}>
                      {template.name}
                    </SelectOption>
                  ))}
              </SelectInput>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="iso">ISO</Label>
              <SelectInput id="iso" value={isoId} onChange={setIsoId}>
                <SelectOption value="">None</SelectOption>
                {(isos.data ?? []).map((iso) => (
                  <SelectOption key={iso.id} value={iso.id}>
                    {iso.name}
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="plan">Plan</Label>
              <SelectInput id="plan" value={planId} onChange={setPlanId}>
                <SelectOption value="">None</SelectOption>
                {(plans.data ?? []).map((plan) => (
                  <SelectOption key={plan.id} value={plan.id}>
                    {plan.name}
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="vpc">VPC</Label>
              <SelectInput id="vpc" value={vpcId} onChange={setVpcId}>
                <SelectOption value="">None</SelectOption>
                {(vpcs.data ?? []).map((vpc) => (
                  <SelectOption key={vpc.id} value={vpc.id}>
                    {vpc.name}
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="ipv6">IPv6</Label>
              <SelectInput id="ipv6" value={ipv6} onChange={setIpv6}>
                <SelectOption value="no">No</SelectOption>
                <SelectOption value="yes">Yes</SelectOption>
              </SelectInput>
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

      {online.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          No node is online. An administrator has to register one and wait for
          its heartbeat.
        </p>
      ) : null}

      <ResourceTable
        title={titles[kind]}
        columns={serverColumns}
        getRowId={(server) => server.id}
        getRowLabel={(server) => server.name}
        queryKey={[...keys.servers, kind]}
        query={(request) =>
          fetchPage<ServerView>("/api/v1/servers", {
            ...request,
            filters: { kind },
          })
        }
        searchPlaceholder={`Search ${titles[kind].toLowerCase()}…`}
        filters={[
          {
            key: "state",
            label: "State",
            type: "select",
            operators: ["eq"],
            options: SERVER_STATES.map((state) => ({
              value: state,
              label: state,
            })),
          },
          {
            key: "tag",
            label: "Tag",
            type: "text",
            operators: ["eq"],
          },
        ]}
        rowActions={(server) => [
          {
            label: "Open",
            icon: ExternalLink,
            onSelect: () =>
              navigate({
                to: "/servers/$serverId",
                params: { serverId: server.id },
              }),
          },
        ]}
        actions={[
          {
            label: "New server",
            icon: Plus,
            disabled: online.length === 0,
            onClick: () => setOpen(true),
          },
        ]}
        refetchInterval={(page) =>
          (page?.data ?? []).some(
            (server) =>
              server.status === "provisioning" || server.status === "deleting",
          )
            ? 1_000
            : false
        }
      />
    </div>
  )
}
