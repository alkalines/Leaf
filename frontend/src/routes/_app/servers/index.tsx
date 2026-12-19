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
import { SelectInput, SelectOption } from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { useOrganizations } from "@/features/settings/hooks"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/servers/")({
  component: ServersScreen,
})

function ServersScreen() {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
  const [open, setOpen] = useState(false)
  const [name, setName] = useState("")
  const [hostname, setHostname] = useState("")
  const [organizationId, setOrganizationId] = useState("")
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
  const organizations = useOrganizations()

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
          image: kind === "game" ? "pelican:vanilla" : "images:alpine/3.22",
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
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-xl font-semibold">{t("servers.list.title")}</h1>
        <Dialog open={open} onOpenChange={setOpen}>
          <DialogTrigger asChild>
            <Button disabled={online.length === 0}>
              {t("servers.list.new")}
            </Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{t("servers.list.new")}</DialogTitle>
              <DialogDescription>
                {t("servers.list.newDescription")}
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
                <Label htmlFor="name">{t("common.name")}</Label>
                <Input
                  id="name"
                  required
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="hostname">{t("common.hostname")}</Label>
                <Input
                  id="hostname"
                  value={hostname}
                  onChange={(event) => setHostname(event.target.value)}
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="kind">{t("common.kind")}</Label>
                <Select value={kind} onValueChange={setKind}>
                  <SelectTrigger id="kind" className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="container">
                      {t("servers.list.kind.container")}
                    </SelectItem>
                    <SelectItem value="vm">
                      {t("servers.list.kind.vm")}
                    </SelectItem>
                    <SelectItem value="game">
                      {t("servers.list.kind.game")}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="node">{t("servers.list.node")}</Label>
                <Select
                  value={nodeId === "" ? undefined : nodeId}
                  onValueChange={setNodeId}
                >
                  <SelectTrigger id="node" className="w-full">
                    <SelectValue placeholder={t("servers.list.pickNode")} />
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
                <Label htmlFor="organization">{t("servers.list.owner")}</Label>
                <SelectInput
                  id="organization"
                  value={organizationId}
                  onChange={setOrganizationId}
                >
                  <SelectOption value="">
                    {t("servers.list.personal")}
                  </SelectOption>
                  {(organizations.data ?? []).map((organization) => (
                    <SelectOption key={organization.id} value={organization.id}>
                      {organization.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="template">{t("servers.list.template")}</Label>
                <SelectInput
                  id="template"
                  value={templateId}
                  onChange={setTemplateId}
                >
                  <SelectOption value="">{t("servers.list.none")}</SelectOption>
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
                <Label htmlFor="iso">{t("servers.list.iso")}</Label>
                <SelectInput id="iso" value={isoId} onChange={setIsoId}>
                  <SelectOption value="">{t("servers.list.none")}</SelectOption>
                  {(isos.data ?? []).map((iso) => (
                    <SelectOption key={iso.id} value={iso.id}>
                      {iso.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="plan">{t("servers.list.plan")}</Label>
                <SelectInput id="plan" value={planId} onChange={setPlanId}>
                  <SelectOption value="">{t("servers.list.none")}</SelectOption>
                  {(plans.data ?? []).map((plan) => (
                    <SelectOption key={plan.id} value={plan.id}>
                      {plan.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="vpc">{t("servers.list.vpc")}</Label>
                <SelectInput id="vpc" value={vpcId} onChange={setVpcId}>
                  <SelectOption value="">{t("servers.list.none")}</SelectOption>
                  {(vpcs.data ?? []).map((vpc) => (
                    <SelectOption key={vpc.id} value={vpc.id}>
                      {vpc.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="ipv6">{t("servers.list.ipv6")}</Label>
                <SelectInput id="ipv6" value={ipv6} onChange={setIpv6}>
                  <SelectOption value="no">{t("servers.list.no")}</SelectOption>
                  <SelectOption value="yes">
                    {t("servers.list.yes")}
                  </SelectOption>
                </SelectInput>
              </div>
              {planChosen ? null : (
                <div className="grid grid-cols-3 gap-3">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="cores">{t("common.cores")}</Label>
                    <Input
                      id="cores"
                      type="number"
                      min="1"
                      value={cores}
                      onChange={(event) => setCores(event.target.value)}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="memory">{t("servers.list.memoryMb")}</Label>
                    <Input
                      id="memory"
                      type="number"
                      min="128"
                      value={memory}
                      onChange={(event) => setMemory(event.target.value)}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="disk">{t("servers.list.diskGb")}</Label>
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
                  {create.isPending ? t("common.creating") : t("common.create")}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        </Dialog>
      </div>

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="filter-tag">{t("servers.list.tag")}</Label>
          <Input
            id="filter-tag"
            placeholder={t("servers.list.anyTag")}
            value={tagFilter}
            onChange={(event) => setTagFilter(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="filter-kind">{t("common.kind")}</Label>
          <SelectInput
            id="filter-kind"
            value={kindFilter}
            onChange={setKindFilter}
          >
            <SelectOption value="">{t("servers.list.anyKind")}</SelectOption>
            <SelectOption value="container">
              {t("servers.list.kind.container")}
            </SelectOption>
            <SelectOption value="vm">{t("servers.list.kind.vm")}</SelectOption>
            <SelectOption value="game">
              {t("servers.list.kind.game")}
            </SelectOption>
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="filter-state">{t("common.state")}</Label>
          <SelectInput
            id="filter-state"
            value={stateFilter}
            onChange={setStateFilter}
          >
            <SelectOption value="">{t("servers.list.anyState")}</SelectOption>
            {[
              "provisioning",
              "running",
              "stopped",
              "error",
              "suspended",
              "deleting",
              "rebuilding",
              "cloning",
              "migrating",
              "resizing",
              "rescuing",
              "restoring_backup",
            ].map((state) => (
              <SelectOption key={state} value={state}>
                {state}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
      </div>

      {online.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t("servers.list.noNodeOnline")}
        </p>
      ) : null}

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{t("common.name")}</TableHead>
            <TableHead>{t("common.kind")}</TableHead>
            <TableHead>{t("common.status")}</TableHead>
            <TableHead>{t("common.cores")}</TableHead>
            <TableHead>{t("common.memory")}</TableHead>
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
                  {t("common.open")}
                </Link>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}
