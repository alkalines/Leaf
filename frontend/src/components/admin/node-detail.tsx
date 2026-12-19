import { useQuery } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import {
  ArrowLeft,
  ArrowRightLeft,
  ClipboardList,
  KeyRound,
  Plus,
  RefreshCw,
  RotateCw,
  Terminal,
  Trash2,
  XCircle,
  Zap,
} from "lucide-react"
import { useMemo, useState } from "react"
import {
  type AllocationView,
  type BatchView,
  type BulkPowerOutcome,
  bulkNodePower,
  cancelTransferBatch,
  collectNodeDiagnostics,
  createAllocation,
  createBulkAllocations,
  getNode,
  getNodeConfiguration,
  getNodeDeployment,
  getNodeOverview,
  issueNodeEnrollmentToken,
  type NodeView,
  probeNode,
  removeAllocation,
  rotateNodeCredential,
  type ServerView,
  startTransferBatch,
} from "@/client"
import {
  SettingsGroup,
  SettingsRow,
  StatCard,
  Surface,
} from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge, nodeStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
  useList,
} from "@/features/admin/kit"
import {
  fetchAllPages,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"

const POWER_ACTIONS = ["start", "stop", "restart", "kill"] as const

/// A query for one document, mapping failures to the panel's error shape.
function useRead<T>(
  queryKey: readonly unknown[],
  fetcher: () => Promise<T>,
  enabled: boolean,
) {
  return useQuery({
    queryKey,
    enabled,
    queryFn: async () => {
      try {
        return await fetcher()
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
}

/// Fetch every page of a collection, narrow it locally, and return one page.
async function fetchFilteredPage<T extends object>(
  path: string,
  request: PageRequest,
  label: (item: T) => string,
  transform?: (items: T[]) => T[],
): Promise<Page<T>> {
  const items = await fetchAllPages<T>(path, { perPage: 200 })
  const base = transform ? transform(items) : items
  const filtered = filterItems(base, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((item) => label(item).toLowerCase().includes(term))
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

type AllocationDraft = { ip: string; port: string; alias: string }
type BlockDraft = { address: string; port: string }
type EndpointCheck = { name: string; result: string }

const emptyAllocationDraft: AllocationDraft = { ip: "", port: "", alias: "" }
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
    return <p className="text-sm text-muted-foreground">Loading</p>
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
            <Badge variant={nodeStatusTone(node.status)}>{node.status}</Badge>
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
                <Badge
                  variant={probe.data.reachable ? "outline" : "destructive"}
                >
                  {probe.data.reachable ? "Reachable" : "Unreachable"}
                </Badge>
                <Badge
                  variant={probe.data.websocket ? "outline" : "destructive"}
                >
                  {probe.data.websocket
                    ? "WebSocket connected"
                    : "No WebSocket"}
                </Badge>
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

function NodeConfiguration({
  node,
  canUpdate,
}: {
  node: NodeView
  canUpdate: boolean
}) {
  const [deployment, setDeployment] = useState("")
  const [rotating, setRotating] = useState(false)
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
  const invalidate = [["nodes", node.id, "configuration"]]
  const showDeployment = useAction(async () => {
    const { data } = await getNodeDeployment({
      path: { id: node.id },
      throwOnError: true,
    })
    setDeployment(data.command)
  }, invalidate)
  const rotate = useAction(async () => {
    const { data } = await rotateNodeCredential({
      path: { id: node.id },
      throwOnError: true,
    })
    setDeployment(`Credential ${data.credential} (scope ${data.scope})`)
  }, invalidate)
  const enrollment = useAction(async () => {
    const { data } = await issueNodeEnrollmentToken({
      path: { id: node.id },
      throwOnError: true,
    })
    setDeployment(`Enrollment token ${data.token} (expires ${data.expires_at})`)
  }, invalidate)

  const document = configuration.data

  return (
    <div className="flex flex-col gap-4">
      <SettingsGroup
        title="Configuration"
        description="The agent configuration document and its deployment command."
        actions={
          canUpdate ? (
            <>
              <Button
                variant="outline"
                size="sm"
                disabled={showDeployment.isPending}
                onClick={() => showDeployment.mutate(undefined)}
              >
                <Terminal className="size-4" />
                Deployment command
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={enrollment.isPending}
                onClick={() => enrollment.mutate(undefined)}
              >
                <KeyRound className="size-4" />
                Enrollment token
              </Button>
              <Button
                variant="destructive"
                size="sm"
                disabled={rotate.isPending}
                onClick={() => setRotating(true)}
              >
                <RotateCw className="size-4" />
                Rotate credential
              </Button>
            </>
          ) : null
        }
      >
        <SettingsRow title="Panel URL">
          {document?.panel_url ?? "—"}
        </SettingsRow>
        <SettingsRow title="Address">
          {document
            ? `${document.scheme}://${document.hostname}:${document.port}`
            : "—"}
        </SettingsRow>
        <SettingsRow title="Daemon ports">
          {document
            ? `${document.daemon_listen_port} listen, ${document.daemon_connect_port} connect, ${document.daemon_sftp_port} SFTP`
            : "—"}
        </SettingsRow>
        <SettingsRow title="Base directory">
          {document?.base_directory ?? "—"}
        </SettingsRow>
        <SettingsRow title="Behind proxy">
          {document ? (document.behind_proxy ? "yes" : "no") : "—"}
        </SettingsRow>
        <SettingsRow title="Credential">
          {document ? (document.credential ?? "redacted") : "—"}
        </SettingsRow>
      </SettingsGroup>
      <ErrorAlert
        error={
          configuration.error ??
          showDeployment.error ??
          rotate.error ??
          enrollment.error
        }
      />
      {deployment === "" ? null : (
        <Surface className="p-4">
          <pre
            role="status"
            className="overflow-auto rounded-lg border bg-muted p-3 text-xs break-all whitespace-pre-wrap"
          >
            {deployment}
          </pre>
        </Surface>
      )}
      <AlertDialog open={rotating} onOpenChange={setRotating}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rotate node credential</AlertDialogTitle>
            <AlertDialogDescription>
              Rotate the credential for {node.name}? The node must be updated
              with the new credential.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={rotate.isPending}
              onClick={() =>
                rotate.mutate(undefined, {
                  onSuccess: () => setRotating(false),
                })
              }
            >
              Rotate credential
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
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
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Endpoint" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "result",
        id: "result",
        header: ({ column }) => (
          <DataGridColumnHeader title="Result" column={column} visibility />
        ),
        cell: ({ row }) => row.original.result,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
            const term = request.search?.trim().toLowerCase() ?? ""
            const searched =
              term === ""
                ? checks
                : checks.filter((check) =>
                    [check.name, check.result].some((value) =>
                      value.toLowerCase().includes(term),
                    ),
                  )
            const filtered = filterItems(searched, request.filter)
            const start = (request.page - 1) * request.perPage

            return {
              data: filtered.slice(start, start + request.perPage),
              meta: {
                page: request.page,
                per_page: request.perPage,
                total: filtered.length,
              },
            }
          }}
          searchPlaceholder="Search endpoint checks…"
          filters={[
            { key: "name", label: "Endpoint", type: "text" },
            { key: "result", label: "Result", type: "text" },
          ]}
          empty="No endpoint checks."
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
  const [addingBlock, setAddingBlock] = useState(false)
  const [blockDraft, setBlockDraft] = useState<BlockDraft>(emptyBlockDraft)
  const [deleting, setDeleting] = useState<AllocationView | null>(null)

  const invalidate = [keys.allocations(nodeId)]
  const add = useAction(async (input: AllocationDraft) => {
    await createAllocation({
      path: { id: nodeId },
      body: {
        ip: input.ip.trim(),
        port: Number.parseInt(input.port, 10),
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
    () => [
      {
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => {
          const address =
            row.original.show_port === false
              ? row.original.ip
              : `${row.original.ip}:${row.original.port}`

          return row.original.alias
            ? `${row.original.alias} (${address})`
            : address
        },
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        id: "server",
        header: ({ column }) => (
          <DataGridColumnHeader title="Server" column={column} visibility />
        ),
        cell: ({ row }) => row.original.server_id ?? "free",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
          fetchFilteredPage<AllocationView>(
            `/api/v1/nodes/${nodeId}/allocations`,
            request,
            (allocation) =>
              allocation.show_port === false
                ? allocation.ip
                : `${allocation.ip}:${allocation.port}`,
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
                    setBlockDraft(emptyBlockDraft)
                    setAddingBlock(true)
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
        description="Bind a port on this node."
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
        <Field
          id="allocation-port"
          label="Port"
          type="number"
          value={allocationDraft.port}
          onChange={(port) => setAllocationDraft({ ...allocationDraft, port })}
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
              setAddingBlock(false)
              setBlockDraft(emptyBlockDraft)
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

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove allocation</AlertDialogTitle>
            <AlertDialogDescription>
              Remove {deleting?.ip}:{deleting?.port}? Servers bound to it are
              unaffected until reassigned.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate(deleting.id, {
                    onSuccess: () => setDeleting(null),
                  })
                }
              }}
            >
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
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
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        id: "state",
        header: ({ column }) => (
          <DataGridColumnHeader title="State" column={column} visibility />
        ),
        cell: ({ row }) => row.original.status,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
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
        query={(request) =>
          fetchFilteredPage<ServerView>(
            "/api/v1/admin/servers",
            request,
            (server) => `${server.name} ${server.status}`,
            (servers) => servers.filter((server) => server.node_id === node.id),
          )
        }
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
        empty="No servers on this node."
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="bulk-power-action">Power action</Label>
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
        </div>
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="batch-target">Target node</Label>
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
        </div>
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
    () => [
      {
        accessorKey: "id",
        id: "id",
        header: ({ column }) => (
          <DataGridColumnHeader title="Batch" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.id}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "status",
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => row.original.status,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "servers",
        header: ({ column }) => (
          <DataGridColumnHeader title="Servers" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.items
            .map((item) => `${item.server_id}: ${item.status}`)
            .join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
          fetchFilteredPage<BatchView>(
            `/api/v1/nodes/${nodeId}/transfer-batches`,
            request,
            (batch) =>
              `${batch.id} ${batch.status} ${batch.source_node} ${batch.target_node}`,
          )
        }
        searchPlaceholder="Search transfer batches…"
        filters={[{ key: "status", label: "Status", type: "text" }]}
        empty="No transfer batches."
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
