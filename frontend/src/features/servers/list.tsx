import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { ExternalLink, Plus } from "lucide-react"
import { useEffect, useState } from "react"
import {
  createServer,
  listAvailableAllocations,
  listEggs,
  listEggVariables,
  listIsos,
  listPlacement,
  listTemplates,
  listVpsPlans,
  type ServerView,
} from "@/client"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { StatusBadge, serverStatusTone } from "@/components/ui/badge"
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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { tableColumns } from "@/features/admin/columns"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

import { useOrganizations } from "@/features/settings/hooks"
import { allocationAddressLabel } from "@/lib/allocation"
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

const serverColumns: ColumnDef<DataGridFeatures, ServerView>[] =
  tableColumns<ServerView>([
    {
      id: "name",
      accessorKey: "name",
      title: "Name",
      cell: (row) => <span className="font-medium">{row.name}</span>,
      resizable: true,
      sorting: true,
    },
    {
      id: "status",
      title: "Status",
      cell: (row) => (
        <div className="flex flex-col gap-1">
          <StatusBadge tone={serverStatusTone(row.status)}>
            {row.status}
          </StatusBadge>
          {row.error_reason ? (
            <span className="max-w-xs text-xs text-destructive">
              {row.error_reason}
            </span>
          ) : null}
        </div>
      ),
      resizable: true,
      sorting: true,
    },
    {
      id: "cores",
      accessorKey: "cores",
      title: "Cores",
      cell: (row) => row.cores,
      resizable: true,
      sorting: true,
    },
    {
      id: "memory",
      accessorKey: "memory_mb",
      title: "Memory",
      cell: (row) => `${row.memory_mb} MB`,
      resizable: true,
      sorting: true,
    },
  ])

type ServerKind = "vm" | "game"

const titles: Record<ServerKind, string> = {
  vm: "Virtual machines",
  game: "Containers",
}

/// A labelled select for the creation dialog's fixed choices.
function ChoiceField({
  id,
  label,
  value,
  onChange,
  options,
}: {
  id: string
  label: string
  value: string
  onChange: (value: string) => void
  options: { value: string; label: string }[]
}) {
  return (
    <Field id={id} label={label}>
      <SelectInput id={id} value={value} onChange={onChange}>
        {options.map((option) => (
          <SelectOption key={option.value} value={option.value}>
            {option.label}
          </SelectOption>
        ))}
      </SelectInput>
    </Field>
  )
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
  const [allocationId, setAllocationId] = useState("")
  const [cores, setCores] = useState("2")
  const [memory, setMemory] = useState("1024")
  const [disk, setDisk] = useState("10")
  const [templateId, setTemplateId] = useState("")
  const [eggId, setEggId] = useState("")
  const [eggValues, setEggValues] = useState<Record<string, string>>({})
  const [startup, setStartup] = useState("")
  const [image, setImage] = useState("")
  const [isoId, setIsoId] = useState("")
  const [planId, setPlanId] = useState("")
  const [ipv6, setIpv6] = useState("no")
  const [externalId, setExternalId] = useState("")
  const [swapMode, setSwapMode] = useState("disabled")
  const [swapMb, setSwapMb] = useState("512")
  const [cpuThreads, setCpuThreads] = useState("")
  const [oomKiller, setOomKiller] = useState("no")
  const [allocationLimit, setAllocationLimit] = useState("0")
  const [databaseLimit, setDatabaseLimit] = useState("0")
  const [backupLimit, setBackupLimit] = useState("0")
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
    queryKey: [...keys.resource("templates"), "vm"],
    enabled: kind === "vm",
    queryFn: async () => {
      try {
        const { data } = await listTemplates({
          query: { kind: "vm" },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })

  const eggs = useQuery({
    queryKey: [...keys.resource("eggs"), "game"],
    enabled: kind === "game",
    queryFn: async () => {
      try {
        const { data } = await listEggs({
          query: { per_page: 200 },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })

  const selectedEgg = (eggs.data ?? []).find((egg) => egg.id === eggId)

  const eggVariables = useQuery({
    queryKey: [...keys.resource("eggs"), eggId, "variables"],
    enabled: kind === "game" && open && eggId !== "",
    queryFn: async () => {
      try {
        const { data } = await listEggVariables({
          path: { id: eggId },
          query: { per_page: 200 },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })
  const allocations = useQuery({
    queryKey: [...keys.placement, "allocations", nodeId],
    enabled: kind === "game" && open && nodeId !== "",
    queryFn: async () => {
      try {
        const { data } = await listAvailableAllocations({
          query: { node_id: nodeId, per_page: 200 },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch {
        return []
      }
    },
  })

  const isos = useQuery({
    queryKey: keys.resource("isos"),
    enabled: kind === "vm",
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
    enabled: kind === "vm",
    queryFn: async () => {
      try {
        const { data } = await listVpsPlans({ throwOnError: true })

        return (data?.data ?? []).filter((plan) => plan.enabled)
      } catch {
        return []
      }
    },
  })

  const create = useMutation({
    mutationFn: async () => {
      const base = {
        node_id: nodeId,
        name,
        kind,
        cores: Number(cores),
        memory_mb: Number(memory),
        disk_gb: Number(disk),
        ...(organizationId === "" ? {} : { organization_id: organizationId }),
      }
      const pelicanLimits = {
        ...(externalId.trim() === "" ? {} : { external_id: externalId.trim() }),
        swap_mb:
          swapMode === "unlimited"
            ? -1
            : swapMode === "limited"
              ? Number(swapMb)
              : 0,
        ...(cpuThreads.trim() === "" ? {} : { cpu_threads: cpuThreads.trim() }),
        oom_killer: oomKiller === "yes",
        allocation_limit: Number(allocationLimit),
        database_limit: Number(databaseLimit),
        backup_limit: Number(backupLimit),
      }
      // Containers are Wings game servers: they follow Pelican's create-server
      // form and run from an egg. VMs keep the Virtualizor fields (hostname,
      // ISO, plan, IPv6).
      const body =
        kind === "game"
          ? {
              ...base,
              ...pelicanLimits,
              egg_id: eggId,
              egg_variables: eggValues,
              ...(allocationId === "" ? {} : { allocation_id: allocationId }),
              ...(startup === "" ? {} : { startup }),
              ...(image === "" ? {} : { image }),
            }
          : {
              ...base,
              template_id: templateId,
              ...(hostname === "" ? {} : { hostname }),
              ...(isoId === "" ? {} : { iso_id: isoId }),
              ...(planId === "" ? {} : { plan_id: planId }),
              ...(ipv6 === "yes" ? { ipv6: true } : {}),
            }
      const { data } = await createServer({ body, throwOnError: true })

      return data
    },
    onSuccess: () => {
      setOpen(false)
      setName("")
      setHostname("")
      setOrganizationId("")
      setAllocationId("")
      setTemplateId("")
      setEggId("")
      setEggValues({})
      setStartup("")
      setImage("")
      setIsoId("")
      setPlanId("")
      setIpv6("no")
      setExternalId("")
      setSwapMode("disabled")
      setSwapMb("512")
      setCpuThreads("")
      setOomKiller("no")
      setAllocationLimit("0")
      setDatabaseLimit("0")
      setBackupLimit("0")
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
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>New server</DialogTitle>
            <DialogDescription>
              It is created on the node you pick and provisioned by the worker.
            </DialogDescription>
          </DialogHeader>

          <form
            className="flex min-w-0 flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              create.mutate()
            }}
          >
            <Field id="name" label="Name">
              <Input
                id="name"
                required
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
            </Field>
            {kind !== "vm" ? (
              <Field id="external-id" label="External ID">
                <Input
                  id="external-id"
                  value={externalId}
                  onChange={(event) => setExternalId(event.target.value)}
                />
              </Field>
            ) : (
              <Field id="hostname" label="Hostname">
                <Input
                  id="hostname"
                  value={hostname}
                  onChange={(event) => setHostname(event.target.value)}
                />
              </Field>
            )}
            <Field id="node" label="Node">
              <Select
                value={nodeId === "" ? undefined : nodeId}
                onValueChange={(value) => {
                  setNodeId(value)
                  setAllocationId("")
                }}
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
            </Field>
            <Field id="organization" label="Owner">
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
            </Field>
            {kind === "game" ? (
              <Field id="allocation" label="Allocation">
                {nodeId === "" ? (
                  <Select disabled>
                    <SelectTrigger id="allocation" className="w-full">
                      <SelectValue placeholder="Pick a node first" />
                    </SelectTrigger>
                  </Select>
                ) : (
                  <SelectInput
                    id="allocation"
                    value={allocationId}
                    onChange={setAllocationId}
                  >
                    <SelectOption value="">Automatic</SelectOption>
                    {(allocations.data ?? []).map((allocation) => (
                      <SelectOption key={allocation.id} value={allocation.id}>
                        {allocationAddressLabel(allocation)}
                      </SelectOption>
                    ))}
                  </SelectInput>
                )}
              </Field>
            ) : null}
            {kind === "game" ? (
              <>
                <Field id="egg" label="Egg">
                  <SelectInput
                    id="egg"
                    value={eggId}
                    onChange={(value) => {
                      setEggId(value)
                      setEggValues({})
                      const egg = (eggs.data ?? []).find(
                        (candidate) => candidate.id === value,
                      )
                      setStartup(egg?.startup_commands[0] ?? "")
                      setImage(egg?.docker_images[0] ?? "")
                    }}
                  >
                    <SelectOption value="">None</SelectOption>
                    {(eggs.data ?? []).map((egg) => (
                      <SelectOption key={egg.id} value={egg.id}>
                        {egg.name}
                      </SelectOption>
                    ))}
                  </SelectInput>
                </Field>
                <Field id="startup" label="Startup command">
                  <SelectInput
                    id="startup"
                    value={startup}
                    onChange={setStartup}
                  >
                    <SelectOption value="">None</SelectOption>
                    {(selectedEgg?.startup_commands ?? []).map((command) => (
                      <SelectOption key={command} value={command}>
                        {command}
                      </SelectOption>
                    ))}
                  </SelectInput>
                </Field>
                <Field id="docker-image" label="Docker image">
                  <SelectInput
                    id="docker-image"
                    value={image}
                    onChange={setImage}
                  >
                    {(selectedEgg?.docker_images ?? []).map((candidate) => (
                      <SelectOption key={candidate} value={candidate}>
                        {candidate}
                      </SelectOption>
                    ))}
                  </SelectInput>
                </Field>
                {(eggVariables.data ?? [])
                  .filter(
                    (variable) =>
                      (variable.user_viewable && variable.user_editable) ||
                      variable.required,
                  )
                  .map((variable) => (
                    <Field
                      key={variable.id}
                      id={`egg-variable-${variable.env_variable}`}
                      label={variable.name}
                    >
                      <Input
                        id={`egg-variable-${variable.env_variable}`}
                        value={
                          eggValues[variable.env_variable] ??
                          variable.default_value
                        }
                        onChange={(event) =>
                          setEggValues((current) => ({
                            ...current,
                            [variable.env_variable]: event.target.value,
                          }))
                        }
                      />
                      {variable.description ? (
                        <p className="text-xs text-muted-foreground">
                          {variable.description}
                        </p>
                      ) : null}
                    </Field>
                  ))}
              </>
            ) : (
              <Field id="operating-system" label="Operating system">
                <SelectInput
                  id="operating-system"
                  value={templateId}
                  onChange={setTemplateId}
                >
                  {(templates.data ?? [])
                    .filter(
                      (template) => template.enabled && template.kind === kind,
                    )
                    .map((template) => (
                      <SelectOption key={template.id} value={template.id}>
                        {template.name}
                      </SelectOption>
                    ))}
                </SelectInput>
              </Field>
            )}
            {kind === "vm" ? (
              <>
                <Field id="iso" label="ISO">
                  <SelectInput id="iso" value={isoId} onChange={setIsoId}>
                    <SelectOption value="">None</SelectOption>
                    {(isos.data ?? []).map((iso) => (
                      <SelectOption key={iso.id} value={iso.id}>
                        {iso.name}
                      </SelectOption>
                    ))}
                  </SelectInput>
                </Field>
                <Field id="plan" label="Plan">
                  <SelectInput id="plan" value={planId} onChange={setPlanId}>
                    <SelectOption value="">None</SelectOption>
                    {(plans.data ?? []).map((plan) => (
                      <SelectOption key={plan.id} value={plan.id}>
                        {plan.name}
                      </SelectOption>
                    ))}
                  </SelectInput>
                </Field>
                <Field id="ipv6" label="IPv6">
                  <SelectInput id="ipv6" value={ipv6} onChange={setIpv6}>
                    <SelectOption value="no">No</SelectOption>
                    <SelectOption value="yes">Yes</SelectOption>
                  </SelectInput>
                </Field>
              </>
            ) : null}
            {planChosen ? null : (
              <div className="grid grid-cols-3 gap-3">
                <Field id="cores" label="Cores">
                  <Input
                    id="cores"
                    type="number"
                    min="1"
                    value={cores}
                    onChange={(event) => setCores(event.target.value)}
                  />
                </Field>
                <Field id="memory" label="Memory MB">
                  <Input
                    id="memory"
                    type="number"
                    min="128"
                    value={memory}
                    onChange={(event) => setMemory(event.target.value)}
                  />
                </Field>
                <Field id="disk" label="Disk GB">
                  <Input
                    id="disk"
                    type="number"
                    min="1"
                    value={disk}
                    onChange={(event) => setDisk(event.target.value)}
                  />
                </Field>
              </div>
            )}
            {kind !== "vm" ? (
              <>
                <ChoiceField
                  id="swap"
                  label="Swap"
                  value={swapMode}
                  onChange={setSwapMode}
                  options={[
                    { value: "disabled", label: "Disabled" },
                    { value: "unlimited", label: "Unlimited" },
                    { value: "limited", label: "Limited" },
                  ]}
                />
                {swapMode === "limited" ? (
                  <Field id="swap-mb" label="Swap MB">
                    <Input
                      id="swap-mb"
                      type="number"
                      min="1"
                      value={swapMb}
                      onChange={(event) => setSwapMb(event.target.value)}
                    />
                  </Field>
                ) : null}
                <Field id="cpu-threads" label="CPU threads">
                  <Input
                    id="cpu-threads"
                    placeholder="e.g. 0-2,4"
                    value={cpuThreads}
                    onChange={(event) => setCpuThreads(event.target.value)}
                  />
                </Field>
                <ChoiceField
                  id="oom-killer"
                  label="OOM killer"
                  value={oomKiller}
                  onChange={setOomKiller}
                  options={[
                    { value: "no", label: "Disabled" },
                    { value: "yes", label: "Enabled" },
                  ]}
                />
                <div className="grid grid-cols-3 gap-3">
                  {[
                    {
                      id: "allocation-limit",
                      label: "Allocation limit",
                      value: allocationLimit,
                      onChange: setAllocationLimit,
                    },
                    {
                      id: "database-limit",
                      label: "Database limit",
                      value: databaseLimit,
                      onChange: setDatabaseLimit,
                    },
                    {
                      id: "backup-limit",
                      label: "Backup limit",
                      value: backupLimit,
                      onChange: setBackupLimit,
                    },
                  ].map((field) => (
                    <Field key={field.id} id={field.id} label={field.label}>
                      <Input
                        id={field.id}
                        type="number"
                        min="0"
                        value={field.value}
                        onChange={(event) => field.onChange(event.target.value)}
                      />
                    </Field>
                  ))}
                </div>
              </>
            ) : null}

            {create.isError ? <ErrorAlert error={create.error} /> : null}

            <DialogFooter>
              <Button
                type="submit"
                disabled={
                  create.isPending ||
                  nodeId === "" ||
                  (kind === "game" && eggId === "") ||
                  (kind === "vm" && templateId === "")
                }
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
