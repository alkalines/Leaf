import { Link } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import {
  ArrowLeft,
  ArrowRightLeft,
  Check,
  ClipboardList,
  Copy,
  Download,
  Plus,
  RefreshCw,
  RotateCw,
  Trash2,
  XCircle,
  Zap,
} from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  type AllocationView,
  type BatchView,
  type BulkPowerOutcome,
  bulkNodePower,
  cancelTransferBatch,
  collectNodeDiagnostics,
  createBulkAllocations,
  getNode,
  getNodeConfiguration,
  getNodeDeployment,
  getNodeFirewall,
  getNodeOverview,
  type NodeView,
  probeNode,
  removeAllocation,
  rotateNodeCredential,
  type ServerView,
  startTransferBatch,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import {
  ErrorAlert,
  LoadingText,
  SettingsGroup,
  SettingsRow,
  StatCard,
  Surface,
} from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import {
  nodeStatusTone,
  serverStatusTone,
  StatusBadge,
} from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { ButtonGroup } from "@/components/ui/button-group"
import { Checkbox } from "@/components/ui/checkbox"
import { tableColumns } from "@/features/admin/columns"
import { allocationAddressLabel } from "@/lib/allocation"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useQueryData,
} from "@/features/admin/kit"
import {
  clientPage,
  fetchAllPages,
  fetchPage,
  type FilterGroup,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

const POWER_ACTIONS = ["start", "stop", "restart", "kill"] as const

/// A query for one document, mapping failures to the panel's error shape.
function useRead<T>(
  queryKey: readonly unknown[],
  fetcher: () => Promise<T>,
  enabled: boolean,
) {
  return useQueryData(queryKey, fetcher, { enabled })
}

type AllocationDraft = { ip: string; ports: string[]; alias: string }
type BlockDraft = { address: string; port: string }
type EndpointCheck = { name: string; result: string }

const emptyAllocationDraft: AllocationDraft = { ip: "", ports: [], alias: "" }
const emptyBlockDraft: BlockDraft = { address: "", port: "" }

/// The node detail screen: overview, configuration and deployment, diagnostics,
/// allocations, bulk server actions, and transfer batches. Every section and
/// control follows the caller's administrative permissions.
export function NodeDetailScreen({ nodeId }: { nodeId: string }) {
  const account = useSession().data
  const can = (permission: string) =>
    account ? hasPermission(account, permission) : false

  const node = useRead(
    keys.node(nodeId),
    async () => {
      const { data } = await getNode({
        path: { id: nodeId },
        throwOnError: true,
      })

      return data
    },
    can("node view"),
  )

  if (node.isError) {
    return <ErrorAlert error={node.error} />
  }

  if (!node.data) {
    return <LoadingText />
  }

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title={node.data.name}
        description={`${node.data.hostname}:${node.data.port}`}
        actions={
          <Button asChild variant="outline" size="sm">
            <Link to="/admin/nodes">
              <ArrowLeft className="size-4" />
              Back to nodes
            </Link>
          </Button>
        }
      />
      <NodeOverview node={node.data} />
      <NodeReportedInstances node={node.data} />
      <NodeStorageLocations node={node.data} />
      {can("firewall view") ? <NodeFirewall nodeId={nodeId} /> : null}
      <NodeConfiguration node={node.data} canUpdate={can("node update")} />
      <NodeDiagnostics nodeId={nodeId} />
      {can("allocation list") ? (
        <NodeAllocations
          nodeId={nodeId}
          canCreate={can("allocation create")}
          canDelete={can("allocation delete")}
        />
      ) : null}
      {can("node update") && can("server list") ? (
        <NodeServers node={node.data} />
      ) : null}
      <NodeTransferBatches nodeId={nodeId} canCancel={can("node update")} />
    </div>
  )
}

function NodeOverview({ node }: { node: NodeView }) {
  const overallocation = (value: number) =>
    value < 0 ? "unlimited" : `${value}%`
  const probe = useRead(
    ["nodes", node.id, "probe"],
    async () => {
      const { data } = await probeNode({
        path: { id: node.id },
        throwOnError: true,
      })

      return data
    },
    true,
  )
  const overview = useRead(
    ["nodes", node.id, "overview"],
    async () => {
      const { data } = await getNodeOverview({
        path: { id: node.id },
        throwOnError: true,
      })

      return data
    },
    true,
  )
  const info = overview.data

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={probe.error ?? overview.error} />
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <StatCard
          label="Status"
          value={
            <StatusBadge tone={nodeStatusTone(node.status)}>
              {node.status}
            </StatusBadge>
          }
        />
        <StatCard
          label="CPU cores"
          value={node.cpu_cores}
          hint={`${node.allocated_cpu_cores} allocated · Overallocation ${overallocation(node.cpu_overallocate_percent)}`}
        />
        <StatCard
          label="Memory"
          value={`${node.memory_total_mb} MB`}
          hint={`${node.allocated_memory_mb} allocated · Overallocation ${overallocation(node.memory_overallocate_percent)}`}
        />
        <StatCard
          label="Disk"
          value={`${node.disk_total_gb} GB`}
          hint={`${node.allocated_disk_gb} allocated · Overallocation ${overallocation(node.disk_overallocate_percent)}`}
        />
      </div>
      <SettingsGroup
        title="Overview"
        description="Capacity, connectivity, software version, and live utilization."
        actions={
          <Button
            variant="outline"
            size="sm"
            disabled={probe.isFetching || overview.isFetching}
            onClick={() => {
              void probe.refetch()
              void overview.refetch()
            }}
          >
            <RefreshCw className="size-4" />
            Refresh
          </Button>
        }
      >
        <SettingsRow title="Connectivity">
          <div className="flex flex-wrap gap-2">
            {probe.data ? (
              <>
                <StatusBadge
                  tone={probe.data.reachable ? "outline" : "destructive"}
                >
                  {probe.data.reachable ? "Reachable" : "Unreachable"}
                </StatusBadge>
                <StatusBadge
                  tone={probe.data.websocket ? "outline" : "destructive"}
                >
                  {probe.data.websocket
                    ? "WebSocket connected"
                    : "No WebSocket"}
                </StatusBadge>
              </>
            ) : null}
          </div>
        </SettingsRow>
        <SettingsRow title="Version">{info?.version ?? "—"}</SettingsRow>
        <SettingsRow title="System">
          {info
            ? `${info.system_info.os} ${info.system_info.kernel} (${info.system_info.architecture})`
            : "—"}
        </SettingsRow>
        <SettingsRow title="CPU">
          {info?.system_info.cpu_model ?? "—"}
        </SettingsRow>
        <SettingsRow title="IP addresses">
          {info ? info.ip_addresses.join(", ") : "—"}
        </SettingsRow>
        <SettingsRow title="Memory in use">
          {info
            ? `${info.utilization.memory_used_mb} of ${info.utilization.memory_total_mb} MB`
            : "—"}
        </SettingsRow>
        <SettingsRow title="Disk in use">
          {info
            ? `${info.utilization.disk_used_gb} of ${info.utilization.disk_total_gb} GB`
            : "—"}
        </SettingsRow>
        <SettingsRow title="Load">
          {info ? (info.utilization.load_centi / 100).toFixed(2) : "—"}
        </SettingsRow>
      </SettingsGroup>
    </div>
  )
}

type ReportedInstanceRow = {
  provider_id: string
  kind: string
  state: string
  uptime_seconds?: number
  rx_bytes?: number
  tx_bytes?: number
}

type LocationInventoryRow = {
  name: string
  kind: string
  path?: string | null
  source?: string | null
  purpose: string
  pool_driver?: string | null
  total_bytes?: number | null
  used_bytes?: number | null
  free_bytes?: number | null
}

type FirewallRuleRow = {
  action: string
  protocol: string
  source: string
  destination: string
  ports: string
}

function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null) {
    return "unknown"
  }
  const units = ["B", "KiB", "MiB", "GiB", "TiB"]
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }

  return unit === 0 ? `${value} B` : `${value.toFixed(1)} ${units[unit]}`
}

function formatCapacity(
  used: number | null | undefined,
  total: number | null | undefined,
): string {
  if (total == null) {
    return "unknown"
  }

  return `${formatBytes(used ?? 0)} of ${formatBytes(total)}`
}

function formatUptime(seconds: number | undefined): string {
  return seconds && seconds > 0 ? `${seconds}s` : "—"
}

function NodeReportedInstances({ node }: { node: NodeView }) {
  const instances: ReportedInstanceRow[] = Array.isArray(
    node.reported_instances,
  )
    ? (node.reported_instances as ReportedInstanceRow[])
    : []
  const columns = useMemo<ColumnDef<DataGridFeatures, ReportedInstanceRow>[]>(
    () =>
      tableColumns<ReportedInstanceRow>([
        {
          id: "provider_id",
          accessorKey: "provider_id",
          title: "Instance",
          cell: (row) => <span className="font-medium">{row.provider_id}</span>,
          hideable: false,
        },
        {
          id: "kind",
          accessorKey: "kind",
          title: "Kind",
          cell: (row) => row.kind,
        },
        {
          id: "state",
          accessorKey: "state",
          title: "State",
          cell: (row) => (
            <StatusBadge tone={serverStatusTone(row.state)}>
              {row.state}
            </StatusBadge>
          ),
        },
        {
          id: "uptime",
          title: "Uptime",
          cell: (row) => formatUptime(row.uptime_seconds),
        },
        {
          id: "network",
          title: "Network",
          cell: (row) =>
            `${formatBytes(row.rx_bytes)} in · ${formatBytes(row.tx_bytes)} out`,
        },
      ]),
    [],
  )

  return (
    <ResourceTable
      title="Reported instances"
      description="Every instance the node reports, including unmanaged ones."
      columns={columns}
      getRowId={(instance) => instance.provider_id}
      getRowLabel={(instance) => instance.provider_id}
      queryKey={["nodes", node.id, "reported-instances", instances]}
      query={async (request) => {
        // server-paging: allowed — reported instances arrive in one node snapshot
        return clientPage(instances, request, (instance) =>
          [instance.provider_id, instance.kind, instance.state].join(" "),
        )
      }}
      searchPlaceholder="Search instances…"
      filters={[
        { key: "provider_id", label: "Instance", type: "text" },
        { key: "kind", label: "Kind", type: "text" },
        { key: "state", label: "State", type: "text" },
      ]}
      showRowActions={false}
    />
  )
}

function NodeStorageLocations({ node }: { node: NodeView }) {
  const locations: LocationInventoryRow[] = Array.isArray(
    node.location_inventory,
  )
    ? (node.location_inventory as LocationInventoryRow[])
    : []
  const columns = useMemo<ColumnDef<DataGridFeatures, LocationInventoryRow>[]>(
    () =>
      tableColumns<LocationInventoryRow>([
        {
          id: "name",
          accessorKey: "name",
          title: "Location",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "kind",
          accessorKey: "kind",
          title: "Kind",
          cell: (row) => row.kind,
        },
        {
          id: "purpose",
          accessorKey: "purpose",
          title: "Purpose",
          cell: (row) => row.purpose,
        },
        {
          id: "path",
          title: "Path",
          cell: (row) => row.path ?? row.source ?? "—",
        },
        {
          id: "usage",
          title: "Usage",
          cell: (row) => formatCapacity(row.used_bytes, row.total_bytes),
        },
        {
          id: "free",
          title: "Free",
          cell: (row) => formatBytes(row.free_bytes),
        },
      ]),
    [],
  )

  return (
    <ResourceTable
      title="Storage locations"
      description="The directory and block locations the node reports, with capacity and usage."
      columns={columns}
      getRowId={(location) => location.name}
      getRowLabel={(location) => location.name}
      queryKey={["nodes", node.id, "storage-locations", locations]}
      query={async (request) => {
        // server-paging: allowed — location inventory arrives in one node snapshot
        return clientPage(locations, request, (location) =>
          [location.name, location.kind, location.purpose, location.path ?? ""]
            .join(" ")
            .trim(),
        )
      }}
      searchPlaceholder="Search locations…"
      filters={[
        { key: "name", label: "Location", type: "text" },
        { key: "purpose", label: "Purpose", type: "text" },
        { key: "kind", label: "Kind", type: "text" },
      ]}
      showRowActions={false}
    />
  )
}

function NodeFirewall({ nodeId }: { nodeId: string }) {
  const firewall = useRead(
    ["nodes", nodeId, "firewall"],
    async () => {
      const { data } = await getNodeFirewall({
        path: { id: nodeId },
        throwOnError: true,
      })

      return data
    },
    true,
  )

  if (firewall.isError) {
    return <ErrorAlert error={firewall.error} />
  }

  if (!firewall.data) {
    return null
  }

  const rules: FirewallRuleRow[] = firewall.data.rules
  const columns = useMemo<ColumnDef<DataGridFeatures, FirewallRuleRow>[]>(
    () =>
      tableColumns<FirewallRuleRow>([
        {
          id: "action",
          accessorKey: "action",
          title: "Action",
          cell: (row) => <span className="font-medium">{row.action}</span>,
          hideable: false,
        },
        {
          id: "protocol",
          accessorKey: "protocol",
          title: "Protocol",
          cell: (row) => row.protocol,
        },
        {
          id: "source",
          accessorKey: "source",
          title: "Source",
          cell: (row) => row.source,
        },
        {
          id: "destination",
          accessorKey: "destination",
          title: "Destination",
          cell: (row) => row.destination,
        },
        {
          id: "ports",
          accessorKey: "ports",
          title: "Ports",
          cell: (row) => row.ports,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <SettingsGroup
        title="Firewall"
        description="The node firewall state and rules the agent reports."
      >
        <SettingsRow title="Kind">{firewall.data.kind}</SettingsRow>
        <SettingsRow title="Supported">
          {firewall.data.supported ? "Yes" : "No"}
        </SettingsRow>
        <SettingsRow title="State">
          <StatusBadge tone={firewall.data.enabled ? "success" : "outline"}>
            {firewall.data.enabled ? "Enabled" : "Disabled"}
          </StatusBadge>
        </SettingsRow>
      </SettingsGroup>
      <ResourceTable
        title="Firewall rules"
        columns={columns}
        getRowId={(rule) =>
          [
            rule.action,
            rule.protocol,
            rule.source,
            rule.destination,
            rule.ports,
          ].join("|")
        }
        getRowLabel={(rule) =>
          `${rule.action} ${rule.protocol} ${rule.source} to ${rule.destination} ${rule.ports}`
        }
        queryKey={["nodes", nodeId, "firewall-rules", rules]}
        query={async (request) => {
          // server-paging: allowed — firewall rules arrive in one node firewall document
          return clientPage(rules, request, (rule) =>
            [
              rule.action,
              rule.protocol,
              rule.source,
              rule.destination,
              rule.ports,
            ].join(" "),
          )
        }}
        searchPlaceholder="Search firewall rules…"
        filters={[
          { key: "action", label: "Action", type: "text" },
          { key: "protocol", label: "Protocol", type: "text" },
          { key: "ports", label: "Ports", type: "text" },
        ]}
        showRowActions={false}
      />
    </div>
  )
}

function NodeConfiguration({
  node,
  canUpdate,
}: {
  node: NodeView
  canUpdate: boolean
}) {
  const [rotating, setRotating] = useState(false)
  const [configCopied, setConfigCopied] = useState(false)
  const configuration = useRead(
    ["nodes", node.id, "configuration"],
    async () => {
      const { data } = await getNodeConfiguration({
        path: { id: node.id },
        throwOnError: true,
      })

      return data
    },
    true,
  )
  const deployment = useRead(
    ["nodes", node.id, "deployment"],
    async () => {
      const { data } = await getNodeDeployment({
        path: { id: node.id },
        throwOnError: true,
      })

      return data
    },
    canUpdate,
  )
  const invalidate = [
    ["nodes", node.id, "configuration"],
    ["nodes", node.id, "deployment"],
  ]
  const rotate = useAction(async () => {
    await rotateNodeCredential({
      path: { id: node.id },
      throwOnError: true,
    })
  }, invalidate)

  const configurationView = configuration.data
  const configYml = canUpdate ? deployment.data?.command : undefined

  async function copyConfig() {
    if (configYml === undefined) {
      return
    }
    try {
      await navigator.clipboard.writeText(configYml)
      setConfigCopied(true)
    } catch {
      toast.error("Could not copy the node configuration.")
    }
  }

  function downloadConfig() {
    if (configYml === undefined) {
      return
    }
    const blob = new Blob([configYml], { type: "text/plain" })
    const url = URL.createObjectURL(blob)
    const anchor = document.createElement("a")
    anchor.href = url
    anchor.download = "config.yml"
    anchor.click()
    URL.revokeObjectURL(url)
  }

  return (
    <div className="flex flex-col gap-4">
      <SettingsGroup
        title="Configuration"
        description="Connection details and the node credential shown to the panel."
        actions={
          canUpdate ? (
            <Button
              variant="destructive"
              size="sm"
              disabled={rotate.isPending}
              onClick={() => setRotating(true)}
            >
              <RotateCw className="size-4" />
              Rotate token
            </Button>
          ) : null
        }
      >
        <SettingsRow title="Panel URL">
          {configurationView?.panel_url ?? "—"}
        </SettingsRow>
        <SettingsRow title="Address">
          {configurationView
            ? `${configurationView.scheme}://${configurationView.hostname}:${configurationView.port}`
            : "—"}
        </SettingsRow>
        <SettingsRow title="Daemon ports">
          {configurationView
            ? `${configurationView.daemon_listen_port} listen, ${configurationView.daemon_connect_port} connect, ${configurationView.daemon_sftp_port} SFTP`
            : "—"}
        </SettingsRow>
        <SettingsRow title="Base directory">
          {configurationView?.base_directory ?? "—"}
        </SettingsRow>
        <SettingsRow title="Behind proxy">
          {configurationView
            ? configurationView.behind_proxy
              ? "yes"
              : "no"
            : "—"}
        </SettingsRow>
        <SettingsRow title="Token">
          {configurationView
            ? (configurationView.credential ?? "redacted")
            : "—"}
        </SettingsRow>
      </SettingsGroup>
      <ErrorAlert
        error={configuration.error ?? deployment.error ?? rotate.error}
      />
      {configYml === undefined ? null : (
        <SettingsGroup
          title="Node configuration file"
          description="Save this file as /etc/leaf/config.yml on the node, or as data/node-config.yml and run just node-up in the dev stack."
          actions={
            <ButtonGroup aria-label="Node configuration file actions">
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void copyConfig()}
              >
                {configCopied ? (
                  <Check className="size-4" />
                ) : (
                  <Copy className="size-4" />
                )}
                Copy config
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={downloadConfig}
              >
                <Download className="size-4" />
                Download config
              </Button>
            </ButtonGroup>
          }
          surfaceClassName="p-4"
        >
          {/* oxlint-disable jsx-a11y/prefer-tag-over-role -- config.yml is shown as preformatted text; a code element would lose the status live region. */}
          <pre
            role="status"
            className="overflow-auto rounded-lg border bg-muted p-3 text-xs break-all whitespace-pre-wrap"
          >
            {configYml}
          </pre>
          {/* oxlint-enable jsx-a11y/prefer-tag-over-role */}
        </SettingsGroup>
      )}
      <ConfirmDialog
        open={rotating}
        onOpenChange={setRotating}
        title="Rotate node token"
        description={
          <>
            Rotate the token for {node.name}? Save the new config.yml on the
            node and restart the agent.
          </>
        }
        confirmLabel="Rotate token"
        pending={rotate.isPending}
        onConfirm={() =>
          rotate.mutate(undefined, {
            onSuccess: () => setRotating(false),
          })
        }
      />
    </div>
  )
}

function NodeDiagnostics({ nodeId }: { nodeId: string }) {
  const [report, setReport] = useState<{
    endpoints: Record<string, string>
    lines: string[]
  } | null>(null)
  const collect = useAction(async () => {
    const { data } = await collectNodeDiagnostics({
      path: { id: nodeId },
      throwOnError: true,
    })
    setReport({ endpoints: data.endpoints, lines: data.log_lines })
  }, [])

  const columns = useMemo<ColumnDef<DataGridFeatures, EndpointCheck>[]>(
    () =>
      tableColumns<EndpointCheck>([
        {
          id: "name",
          accessorKey: "name",
          title: "Endpoint",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "result",
          accessorKey: "result",
          title: "Result",
          cell: (row) => row.result,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <SettingsGroup
        title="Diagnostics and logs"
        description="Redacted log lines and endpoint checks collected from the node."
        actions={
          <Button
            variant="outline"
            size="sm"
            disabled={collect.isPending}
            onClick={() => collect.mutate(undefined)}
          >
            <ClipboardList className="size-4" />
            Collect diagnostics
          </Button>
        }
      >
        <div className="flex flex-col gap-2 p-4">
          <h3 className="text-sm font-medium">Log lines</h3>
          {report ? (
            <pre className="max-h-64 overflow-auto rounded-lg border bg-muted p-3 text-xs whitespace-pre-wrap">
              {report.lines.length === 0
                ? "No log lines."
                : report.lines.join("\n")}
            </pre>
          ) : (
            <p className="text-sm text-muted-foreground">
              Collect diagnostics to inspect the node.
            </p>
          )}
        </div>
      </SettingsGroup>
      <ErrorAlert error={collect.error} />
      {report ? (
        <ResourceTable
          title="Endpoint checks"
          columns={columns}
          getRowId={(check) => check.name}
          getRowLabel={(check) => check.name}
          queryKey={["nodes", nodeId, "diagnostics-endpoints", report]}
          query={async (request) => {
            const checks = Object.entries(report.endpoints).map(
              ([name, result]) => ({ name, result }),
            )

            // server-paging: allowed — node diagnostic checks arrive in one report
            return clientPage(checks, request, (check) =>
              [check.name, check.result].join(" "),
            )
          }}
          searchPlaceholder="Search endpoint checks…"
          filters={[
            { key: "name", label: "Endpoint", type: "text" },
            { key: "result", label: "Result", type: "text" },
          ]}
          showRowActions={false}
        />
      ) : null}
    </div>
  )
}

function NodeAllocations({
  nodeId,
  canCreate,
  canDelete,
}: {
  nodeId: string
  canCreate: boolean
  canDelete: boolean
}) {
  const [addingAllocation, setAddingAllocation] = useState(false)
  const [allocationDraft, setAllocationDraft] =
    useState<AllocationDraft>(emptyAllocationDraft)
  const {
    open: addingBlock,
    setOpen: setAddingBlock,
    draft: blockDraft,
    setDraft: setBlockDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyBlockDraft)
  const [deleting, setDeleting] = useState<AllocationView | null>(null)

  const invalidate = [keys.allocations(nodeId)]
  const add = useAction(async (input: AllocationDraft) => {
    await createBulkAllocations({
      path: { id: nodeId },
      body: {
        address: input.ip.trim(),
        ports: input.ports,
        alias: input.alias.trim() === "" ? null : input.alias.trim(),
      },
      throwOnError: true,
    })
  }, invalidate)
  const addBlock = useAction(async (input: BlockDraft) => {
    await createBulkAllocations({
      path: { id: nodeId },
      body: {
        address: input.address.trim(),
        port: input.port.trim() === "" ? null : Number.parseInt(input.port, 10),
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => removeAllocation({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const columns = useMemo<ColumnDef<DataGridFeatures, AllocationView>[]>(
    () =>
      tableColumns<AllocationView>([
        {
          id: "address",
          title: "Address",
          cell: (row) => allocationAddressLabel(row),
          hideable: false,
        },
        {
          id: "server",
          title: "Server",
          cell: (row) => row.server_id ?? "free",
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={remove.error} />
      <ResourceTable
        title="Allocations"
        description="Addresses that servers on this node can bind."
        columns={columns}
        getRowId={(allocation) => allocation.id}
        getRowLabel={(allocation) => `${allocation.ip}:${allocation.port}`}
        queryKey={keys.allocations(nodeId)}
        query={(request) =>
          fetchPage<AllocationView>(
            `/api/v1/nodes/${nodeId}/allocations`,
            request,
          )
        }
        searchPlaceholder="Search allocations…"
        filters={[
          { key: "ip", label: "IP", type: "text" },
          { key: "alias", label: "Alias", type: "text" },
        ]}
        actions={
          canCreate
            ? [
                {
                  label: "Add allocation",
                  icon: Plus,
                  onClick: () => {
                    setAllocationDraft(emptyAllocationDraft)
                    setAddingAllocation(true)
                  },
                },
                {
                  label: "Add block",
                  icon: Plus,
                  onClick: () => {
                    openSheet()
                  },
                },
              ]
            : []
        }
        showRowActions={canDelete}
        rowActions={(allocation) => [
          {
            label: "Remove",
            icon: Trash2,
            destructive: true,
            onSelect: () => setDeleting(allocation),
          },
        ]}
      />

      <FormSheet
        open={addingAllocation}
        onOpenChange={setAddingAllocation}
        title="Add allocation"
        description="Bind ports on this node."
        submitLabel="Add allocation"
        pending={add.isPending}
        error={add.error}
        onSubmit={() =>
          add.mutate(allocationDraft, {
            onSuccess: () => {
              setAddingAllocation(false)
              setAllocationDraft(emptyAllocationDraft)
            },
          })
        }
      >
        <Field
          id="allocation-ip"
          label="IP address"
          value={allocationDraft.ip}
          onChange={(ip) => setAllocationDraft({ ...allocationDraft, ip })}
          required
        />
        <MultiValueInput
          id="allocation-port"
          label="Port"
          value={allocationDraft.ports}
          onChange={(ports) =>
            setAllocationDraft({ ...allocationDraft, ports })
          }
          placeholder="25565, 25565+5, 25565-25576"
          required
        />
        <Field
          id="allocation-alias"
          label="Alias"
          value={allocationDraft.alias}
          onChange={(alias) =>
            setAllocationDraft({ ...allocationDraft, alias })
          }
        />
      </FormSheet>

      <FormSheet
        open={addingBlock}
        onOpenChange={setAddingBlock}
        title="Add block"
        description="Add a CIDR block or port range of allocations."
        submitLabel="Add block"
        pending={addBlock.isPending}
        error={addBlock.error}
        onSubmit={() =>
          addBlock.mutate(blockDraft, {
            onSuccess: () => {
              closeSheet()
            },
          })
        }
      >
        <Field
          id="allocation-block-address"
          label="IP or block (CIDR)"
          value={blockDraft.address}
          onChange={(address) => setBlockDraft({ ...blockDraft, address })}
          required
        />
        <Field
          id="allocation-block-port"
          label="Port (optional)"
          type="number"
          value={blockDraft.port}
          onChange={(port) => setBlockDraft({ ...blockDraft, port })}
        />
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Remove allocation"
        description={
          <>
            Remove {deleting?.ip}:{deleting?.port}? Servers bound to it are
            unaffected until reassigned.
          </>
        }
        confirmLabel="Remove"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) {
            remove.mutate(deleting.id, {
              onSuccess: () => setDeleting(null),
            })
          }
        }}
      />
    </div>
  )
}

/// Servers on the node, with bulk power actions and a transfer batch over the
/// servers the administrator selects.
function NodeServers({ node }: { node: NodeView }) {
  const [selected, setSelected] = useState<string[]>([])
  const [powerOpen, setPowerOpen] = useState(false)
  const [action, setAction] = useState<string>("stop")
  const [transferOpen, setTransferOpen] = useState(false)
  const [targetNode, setTargetNode] = useState("")
  const [transferError, setTransferError] = useState<string | null>(null)
  const [outcomes, setOutcomes] = useState<BulkPowerOutcome[]>([])

  const targets = useList(keys.nodes, () =>
    // server-paging: allowed — node targets for the bulk action form are not paged
    fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 200 }),
  )

  const invalidate = [
    ["nodes", node.id, "servers"],
    ["nodes", node.id, "batches"],
  ]
  const bulk = useAction(async () => {
    const { data } = await bulkNodePower({
      path: { id: node.id },
      body: { action, servers: selected },
      throwOnError: true,
    })
    setOutcomes(data)
  }, invalidate)
  const transfer = useAction(async () => {
    await startTransferBatch({
      path: { id: node.id },
      body: { servers: selected, target_node: targetNode },
      throwOnError: true,
    })
  }, invalidate)

  const columns = useMemo<ColumnDef<DataGridFeatures, ServerView>[]>(
    () => [
      {
        id: "select",
        header: () => null,
        cell: ({ row }) => (
          <Checkbox
            aria-label={`Select ${row.original.name}`}
            checked={selected.includes(row.original.id)}
            onCheckedChange={() =>
              setSelected((previous) =>
                previous.includes(row.original.id)
                  ? previous.filter((value) => value !== row.original.id)
                  : [...previous, row.original.id],
              )
            }
          />
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      ...tableColumns<ServerView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "state",
          title: "State",
          cell: (row) => row.status,
        },
      ]),
    ],
    [selected],
  )

  const candidates = (targets.data ?? []).filter(
    (candidate) => candidate.id !== node.id,
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={bulk.error ?? transfer.error ?? targets.error} />
      <ResourceTable
        title="Servers"
        description="Select servers to apply a power action or move them to another node."
        columns={columns}
        getRowId={(server) => server.id}
        getRowLabel={(server) => server.name}
        queryKey={["nodes", node.id, "servers"]}
        query={(request) => {
          const fixed: FilterGroup = {
            combinator: "and",
            rules: [
              { field: "node_id", op: "eq", value: node.id },
              ...(request.filter?.rules ?? []),
            ],
          }

          return fetchPage<ServerView>("/api/v1/admin/servers", {
            ...request,
            filter: fixed,
          })
        }}
        searchPlaceholder="Search servers…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "status", label: "State", type: "text" },
        ]}
        actions={[
          {
            label: "Apply power action",
            icon: Zap,
            disabled: selected.length === 0 || bulk.isPending,
            onClick: () => setPowerOpen(true),
          },
          {
            label: "Start transfer batch",
            icon: ArrowRightLeft,
            disabled: selected.length === 0 || transfer.isPending,
            onClick: () => {
              setTransferError(null)
              setTransferOpen(true)
            },
          },
        ]}
        showRowActions={false}
      />

      {outcomes.length > 0 ? (
        <Surface className="flex flex-col gap-2 p-4">
          <h2 className="text-sm font-medium">Power results</h2>
          <ul className="flex flex-col gap-1 text-sm">
            {outcomes.map((outcome) => (
              <li key={outcome.server_id}>
                {outcome.server_id} — {outcome.status}
                {outcome.error ? `: ${outcome.error}` : ""}
              </li>
            ))}
          </ul>
        </Surface>
      ) : null}

      <FormSheet
        open={powerOpen}
        onOpenChange={setPowerOpen}
        title="Apply power action"
        description={`Apply the action to ${selected.length} selected servers.`}
        submitLabel="Apply power action"
        pending={bulk.isPending}
        error={bulk.error}
        onSubmit={() =>
          bulk.mutate(undefined, { onSuccess: () => setPowerOpen(false) })
        }
      >
        <Field id="bulk-power-action" label="Power action">
          <SelectInput
            id="bulk-power-action"
            value={action}
            onChange={setAction}
            ariaLabel="Power action"
          >
            {POWER_ACTIONS.map((value) => (
              <SelectOption key={value} value={value}>
                {value}
              </SelectOption>
            ))}
          </SelectInput>
        </Field>
      </FormSheet>

      <FormSheet
        open={transferOpen}
        onOpenChange={setTransferOpen}
        title="Start transfer batch"
        description={`Move ${selected.length} selected servers to another node.`}
        submitLabel="Start transfer batch"
        pending={transfer.isPending}
        error={transfer.error ?? transferError}
        onSubmit={() => {
          if (targetNode.trim() === "") {
            setTransferError("Pick a target node.")
            return
          }
          setTransferError(null)
          transfer.mutate(undefined, {
            onSuccess: () => setTransferOpen(false),
          })
        }}
      >
        <Field id="batch-target" label="Target node">
          <SelectInput
            id="batch-target"
            value={targetNode}
            onChange={setTargetNode}
            ariaLabel="Target node"
          >
            <SelectOption value="">Pick a target node</SelectOption>
            {candidates.map((candidate) => (
              <SelectOption key={candidate.id} value={candidate.id}>
                {candidate.name}
              </SelectOption>
            ))}
          </SelectInput>
        </Field>
      </FormSheet>
    </div>
  )
}

/// Transfer batches that touch the node, cancellable by node administrators.
function NodeTransferBatches({
  nodeId,
  canCancel,
}: {
  nodeId: string
  canCancel: boolean
}) {
  const cancel = useAction(
    (id: string) => cancelTransferBatch({ path: { id }, throwOnError: true }),
    [["nodes", nodeId, "batches"]],
  )

  const columns = useMemo<ColumnDef<DataGridFeatures, BatchView>[]>(
    () =>
      tableColumns<BatchView>([
        {
          id: "id",
          accessorKey: "id",
          title: "Batch",
          cell: (row) => <span className="font-medium">{row.id}</span>,
          hideable: false,
        },
        {
          id: "status",
          accessorKey: "status",
          title: "Status",
          cell: (row) => row.status,
        },
        {
          id: "servers",
          title: "Servers",
          cell: (row) =>
            row.items
              .map((item) => `${item.server_id}: ${item.status}`)
              .join(", "),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={cancel.error} />
      <ResourceTable
        title="Transfer batches"
        description="Batch transfers that use this node as source or target."
        columns={columns}
        getRowId={(batch) => batch.id}
        getRowLabel={(batch) => batch.id}
        queryKey={["nodes", nodeId, "batches"]}
        query={(request) =>
          fetchPage<BatchView>(
            `/api/v1/nodes/${nodeId}/transfer-batches`,
            request,
          )
        }
        searchPlaceholder="Search transfer batches…"
        filters={[{ key: "status", label: "Status", type: "text" }]}
        showRowActions={canCancel}
        rowActions={(batch): RowAction[] => [
          {
            label: "Cancel",
            icon: XCircle,
            destructive: true,
            disabled: cancel.isPending,
            onSelect: () => cancel.mutate(batch.id),
          },
        ]}
      />
    </div>
  )
}
