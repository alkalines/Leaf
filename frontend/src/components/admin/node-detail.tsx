import { useQuery } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { useState } from "react"
import {
  adminListServers,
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
  listAllocations,
  listNodes,
  listTransferBatches,
  type NodeView,
  probeNode,
  removeAllocation,
  rotateNodeCredential,
  startTransferBatch,
} from "@/client"
import { StatCard } from "@/components/interface/primitives"
import { Badge, nodeStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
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

// Percentages are formatted per screen so the unlimited label follows the active language.

/// The node detail screen: overview, configuration and deployment, diagnostics,
/// allocations, bulk server actions, and transfer batches. Every section and
/// control follows the caller's administrative permissions.
export function NodeDetailScreen({ nodeId }: { nodeId: string }) {
  const session = useSession()
  const account = session.data
  const { t } = useTranslation()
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
    return (
      <p className="text-sm text-muted-foreground">{t("common.loading")}</p>
    )
  }

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title={node.data.name}
        description={`${node.data.hostname}:${node.data.port}`}
        actions={
          <Button asChild variant="outline" size="sm">
            <Link to="/admin/nodes">{t("admin.node.back")}</Link>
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
  const { t } = useTranslation()
  const overallocation = (value: number) =>
    value < 0 ? t("common.unlimited") : `${value}%`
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
    <Section
      title={t("admin.node.overview")}
      description={t("admin.node.overviewDesc")}
      error={probe.error ?? overview.error}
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
          {t("admin.node.refresh")}
        </Button>
      }
    >
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <StatCard
          label={t("common.status")}
          value={
            <Badge variant={nodeStatusTone(node.status)}>{node.status}</Badge>
          }
        />
        <StatCard
          label={t("admin.node.cpuCores")}
          value={node.cpu_cores}
          hint={`${t("admin.node.allocated", { value: node.allocated_cpu_cores })} · ${t(
            "admin.node.overallocation",
            {
              value: overallocation(node.cpu_overallocate_percent),
            },
          )}`}
        />
        <StatCard
          label={t("admin.node.memory")}
          value={`${node.memory_total_mb} MB`}
          hint={`${t("admin.node.allocated", { value: node.allocated_memory_mb })} · ${t(
            "admin.node.overallocation",
            {
              value: overallocation(node.memory_overallocate_percent),
            },
          )}`}
        />
        <StatCard
          label={t("admin.node.disk")}
          value={`${node.disk_total_gb} GB`}
          hint={`${t("admin.node.allocated", { value: node.allocated_disk_gb })} · ${t(
            "admin.node.overallocation",
            {
              value: overallocation(node.disk_overallocate_percent),
            },
          )}`}
        />
      </div>
      <div className="flex flex-wrap gap-2 text-sm">
        {probe.data ? (
          <>
            <Badge variant={probe.data.reachable ? "default" : "destructive"}>
              {probe.data.reachable
                ? t("admin.node.reachable")
                : t("admin.node.unreachable")}
            </Badge>
            <Badge variant={probe.data.websocket ? "default" : "destructive"}>
              {probe.data.websocket
                ? t("admin.node.wsConnected")
                : t("admin.node.noWs")}
            </Badge>
          </>
        ) : null}
      </div>
      {info ? (
        <div className="grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-4">
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.version")}
            </span>{" "}
            {info.version}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.system")}
            </span>{" "}
            {info.system_info.os} {info.system_info.kernel} (
            {info.system_info.architecture})
          </p>
          <p>
            <span className="text-muted-foreground">{t("admin.node.cpu")}</span>{" "}
            {info.system_info.cpu_model}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.ipAddresses")}
            </span>{" "}
            {info.ip_addresses.join(", ")}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.memoryInUse")}
            </span>{" "}
            {t("admin.node.memoryInUseValue", {
              used: info.utilization.memory_used_mb,
              total: info.utilization.memory_total_mb,
            })}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.diskInUse")}
            </span>{" "}
            {t("admin.node.diskInUseValue", {
              used: info.utilization.disk_used_gb,
              total: info.utilization.disk_total_gb,
            })}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.load")}
            </span>{" "}
            {(info.utilization.load_centi / 100).toFixed(2)}
          </p>
        </div>
      ) : null}
    </Section>
  )
}

function NodeConfiguration({
  node,
  canUpdate,
}: {
  node: NodeView
  canUpdate: boolean
}) {
  const { t } = useTranslation()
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
  const [deployment, setDeployment] = useState("")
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
    setDeployment(
      t("admin.node.credentialValue", {
        credential: data.credential,
        scope: data.scope,
      }),
    )
  }, invalidate)
  const enrollment = useAction(async () => {
    const { data } = await issueNodeEnrollmentToken({
      path: { id: node.id },
      throwOnError: true,
    })
    setDeployment(
      t("admin.node.enrollmentValue", {
        token: data.token,
        expires: data.expires_at,
      }),
    )
  }, invalidate)

  const document = configuration.data

  return (
    <Section
      title={t("admin.node.configuration")}
      description={t("admin.node.configurationDesc")}
      error={
        configuration.error ??
        showDeployment.error ??
        rotate.error ??
        enrollment.error
      }
      actions={
        canUpdate ? (
          <>
            <Button
              variant="outline"
              size="sm"
              disabled={showDeployment.isPending}
              onClick={() => showDeployment.mutate(undefined)}
            >
              {t("admin.node.deploymentCommand")}
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={enrollment.isPending}
              onClick={() => enrollment.mutate(undefined)}
            >
              {t("admin.node.enrollmentToken")}
            </Button>
            <Button
              variant="destructive"
              size="sm"
              disabled={rotate.isPending}
              onClick={() => rotate.mutate(undefined)}
            >
              {t("admin.node.rotateCredential")}
            </Button>
          </>
        ) : null
      }
    >
      {document ? (
        <div className="grid gap-2 text-sm sm:grid-cols-2 lg:grid-cols-3">
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.panelUrl")}
            </span>{" "}
            {document.panel_url}
          </p>
          <p>
            <span className="text-muted-foreground">{t("common.address")}</span>{" "}
            {document.scheme}://{document.hostname}:{document.port}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.daemonPorts")}
            </span>{" "}
            {t("admin.node.daemonPortsValue", {
              listen: document.daemon_listen_port,
              connect: document.daemon_connect_port,
              sftp: document.daemon_sftp_port,
            })}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.baseDirectory")}
            </span>{" "}
            {document.base_directory}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.behindProxy")}
            </span>{" "}
            {document.behind_proxy ? t("common.yes") : t("common.no")}
          </p>
          <p>
            <span className="text-muted-foreground">
              {t("admin.node.credential")}
            </span>{" "}
            {document.credential ?? t("admin.node.redacted")}
          </p>
        </div>
      ) : null}
      {deployment === "" ? null : (
        <pre
          role="status"
          className="overflow-auto rounded-lg border bg-muted p-3 text-xs break-all whitespace-pre-wrap"
        >
          {deployment}
        </pre>
      )}
    </Section>
  )
}

function NodeDiagnostics({ nodeId }: { nodeId: string }) {
  const { t } = useTranslation()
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

  return (
    <Section
      title={t("admin.node.diagnostics")}
      description={t("admin.node.diagnosticsDesc")}
      error={collect.error}
      actions={
        <Button
          variant="outline"
          size="sm"
          disabled={collect.isPending}
          onClick={() => collect.mutate(undefined)}
        >
          {t("admin.node.collect")}
        </Button>
      }
    >
      {report ? (
        <>
          <DataTable
            rows={Object.entries(report.endpoints)}
            rowKey={([name]) => name}
            empty={t("admin.node.noEndpointChecks")}
            columns={[
              { header: t("admin.node.endpoint"), render: ([name]) => name },
              { header: t("common.result"), render: ([, result]) => result },
            ]}
          />
          <pre className="max-h-64 overflow-auto rounded-lg border bg-muted p-3 text-xs">
            {report.lines.length === 0
              ? t("admin.node.noLogLines")
              : report.lines.join("\n")}
          </pre>
        </>
      ) : null}
    </Section>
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
  const { t } = useTranslation()
  const allocations = useList(keys.allocations(nodeId), async () => {
    const { data } = await listAllocations({
      path: { id: nodeId },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const invalidate = [keys.allocations(nodeId)]
  const [ip, setIp] = useText()
  const [port, setPort] = useText()
  const [alias, setAlias] = useText()
  const [blockAddress, setBlockAddress] = useText()
  const [blockPort, setBlockPort] = useText()
  const add = useAction(async () => {
    await createAllocation({
      path: { id: nodeId },
      body: {
        ip: ip.trim(),
        port: Number.parseInt(port, 10),
        alias: alias.trim() === "" ? null : alias.trim(),
      },
      throwOnError: true,
    })
  }, invalidate)
  const addBlock = useAction(async () => {
    await createBulkAllocations({
      path: { id: nodeId },
      body: {
        address: blockAddress.trim(),
        port: blockPort.trim() === "" ? null : Number.parseInt(blockPort, 10),
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => removeAllocation({ path: { id }, throwOnError: true }),
    invalidate,
  )

  return (
    <Section
      title={t("admin.node.allocations")}
      description={t("admin.node.allocationsDesc")}
      error={allocations.error ?? add.error ?? addBlock.error ?? remove.error}
    >
      {canCreate ? (
        <>
          <FormRow
            submit={t("admin.node.addAllocation")}
            pending={add.isPending}
            onSubmit={() => add.mutate(undefined)}
          >
            <Field
              id="allocation-ip"
              label={t("admin.node.ipAddress")}
              value={ip}
              onChange={setIp}
              required
            />
            <Field
              id="allocation-port"
              label={t("common.port")}
              type="number"
              value={port}
              onChange={setPort}
              required
            />
            <Field
              id="allocation-alias"
              label={t("admin.node.alias")}
              value={alias}
              onChange={setAlias}
            />
          </FormRow>
          <FormRow
            submit={t("admin.node.addBlock")}
            pending={addBlock.isPending}
            onSubmit={() => addBlock.mutate(undefined)}
          >
            <Field
              id="allocation-block-address"
              label={t("admin.node.ipOrBlock")}
              value={blockAddress}
              onChange={setBlockAddress}
              required
            />
            <Field
              id="allocation-block-port"
              label={t("admin.node.portOptional")}
              type="number"
              value={blockPort}
              onChange={setBlockPort}
            />
          </FormRow>
        </>
      ) : null}
      <DataTable
        rows={allocations.data ?? []}
        rowKey={(row) => row.id}
        empty={t("admin.node.noAllocations")}
        columns={[
          {
            header: t("common.address"),
            render: (row) => {
              const address =
                row.show_port === false ? row.ip : `${row.ip}:${row.port}`

              return row.alias ? `${row.alias} (${address})` : address
            },
          },
          {
            header: t("admin.node.server"),
            render: (row) => row.server_id ?? t("admin.node.free"),
          },
          {
            header: "",
            render: (row) =>
              canDelete ? (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(row.id)}
                >
                  {t("common.remove")}
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}

/// Servers on the node, with bulk power actions and a transfer batch over the
/// servers the administrator selects.
function NodeServers({ node }: { node: NodeView }) {
  const { t } = useTranslation()
  const servers = useList(["nodes", node.id, "servers"], async () => {
    const { data } = await adminListServers({ throwOnError: true })

    return (data?.data ?? []).filter((server) => server.node_id === node.id)
  })
  const targets = useList(keys.nodes, async () => {
    const { data } = await listNodes({ throwOnError: true })

    return (data?.data ?? []).filter((candidate) => candidate.id !== node.id)
  })
  const invalidate = [
    ["nodes", node.id, "servers"],
    ["nodes", node.id, "batches"],
  ]

  const [selected, setSelected] = useState<string[]>([])
  const [action, setAction] = useState<string>("stop")
  const [targetNode, setTargetNode] = useState("")
  const [outcomes, setOutcomes] = useState<BulkPowerOutcome[]>([])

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

  const toggle = (id: string) =>
    setSelected((previous) =>
      previous.includes(id)
        ? previous.filter((value) => value !== id)
        : [...previous, id],
    )

  return (
    <Section
      title={t("admin.node.servers")}
      description={t("admin.node.serversDesc")}
      error={servers.error ?? targets.error ?? bulk.error ?? transfer.error}
    >
      <DataTable
        rows={servers.data ?? []}
        rowKey={(row) => row.id}
        empty={t("admin.node.noServers")}
        columns={[
          {
            header: "",
            render: (row) => (
              <input
                type="checkbox"
                aria-label={t("admin.node.select", { name: row.name })}
                checked={selected.includes(row.id)}
                onChange={() => toggle(row.id)}
              />
            ),
          },
          { header: t("common.name"), render: (row) => row.name },
          { header: t("common.state"), render: (row) => row.status },
        ]}
      />
      <FormRow
        submit={t("admin.node.applyPower")}
        pending={bulk.isPending}
        onSubmit={() => bulk.mutate(undefined)}
      >
        <SelectInput
          id="bulk-power-action"
          value={action}
          onChange={setAction}
          ariaLabel={t("admin.node.powerAction")}
        >
          {POWER_ACTIONS.map((value) => (
            <SelectOption key={value} value={value}>
              {value}
            </SelectOption>
          ))}
        </SelectInput>
      </FormRow>
      {outcomes.length > 0 ? (
        <DataTable
          rows={outcomes}
          rowKey={(row) => row.server_id}
          columns={[
            { header: t("admin.node.server"), render: (row) => row.server_id },
            { header: t("admin.node.outcome"), render: (row) => row.status },
            {
              header: t("admin.node.detail"),
              render: (row) => row.error ?? "",
            },
          ]}
        />
      ) : null}
      <FormRow
        submit={t("admin.node.startBatch")}
        pending={transfer.isPending}
        onSubmit={() => transfer.mutate(undefined)}
      >
        <SelectInput
          id="batch-target"
          value={targetNode}
          onChange={setTargetNode}
          ariaLabel={t("admin.node.targetNode")}
        >
          <SelectOption value="">{t("admin.node.pickTargetNode")}</SelectOption>
          {(targets.data ?? []).map((candidate) => (
            <SelectOption key={candidate.id} value={candidate.id}>
              {candidate.name}
            </SelectOption>
          ))}
        </SelectInput>
      </FormRow>
    </Section>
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
  const { t } = useTranslation()
  const batches = useList(["nodes", nodeId, "batches"], async () => {
    const { data } = await listTransferBatches({
      path: { id: nodeId },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const cancel = useAction(
    (id: string) => cancelTransferBatch({ path: { id }, throwOnError: true }),
    [["nodes", nodeId, "batches"]],
  )

  return (
    <Section
      title={t("admin.node.batches")}
      description={t("admin.node.batchesDesc")}
      error={batches.error ?? cancel.error}
    >
      <DataTable
        rows={batches.data ?? []}
        rowKey={(row) => row.id}
        empty={t("admin.node.noBatches")}
        columns={[
          { header: t("admin.node.batch"), render: (row) => row.id },
          { header: t("common.status"), render: (row) => row.status },
          {
            header: t("admin.node.servers"),
            render: (row) =>
              row.items
                .map((item) => `${item.server_id}: ${item.status}`)
                .join(", "),
          },
          {
            header: "",
            render: (row) =>
              canCancel ? (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={cancel.isPending}
                  onClick={() => cancel.mutate(row.id)}
                >
                  {t("admin.node.cancel")}
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}
