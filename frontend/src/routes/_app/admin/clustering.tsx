import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  addNodeToGroup,
  addServerToGroup,
  createNodeGroup,
  createServerGroup,
  deleteNodeGroup,
  deleteServerGroup,
  listBaremetal,
  listImportSources,
  listLoadBalancers,
  listNodeGroups,
  listPassthroughDevices,
  listServerGroups,
  refreshPassthroughDevices,
  setImportDiscovered,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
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
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/admin/clustering")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "clustering list",
      "import list",
      "baremetal list",
      "load-balancer list",
      "passthrough list",
      "node list",
    ])
  },
  component: ClusteringScreen,
})

function ClusteringScreen() {
  const { t } = useTranslation()
  const nodeGroups = useList(["clustering", "node-groups"], async () => {
    const { data } = await listNodeGroups({ throwOnError: true })

    return data?.data ?? []
  })
  const serverGroups = useList(["clustering", "server-groups"], async () => {
    const { data } = await listServerGroups({ throwOnError: true })

    return data?.data ?? []
  })
  const imports = useList(["clustering", "imports"], async () => {
    const { data } = await listImportSources({ throwOnError: true })

    return data?.data ?? []
  })
  const baremetal = useList(["clustering", "baremetal"], async () => {
    const { data } = await listBaremetal({ throwOnError: true })

    return data?.data ?? []
  })
  const balancers = useList(["clustering", "load-balancers"], async () => {
    const { data } = await listLoadBalancers({ throwOnError: true })

    return data?.data ?? []
  })
  const passthrough = useList(["clustering", "passthrough"], async () => {
    const { data } = await listPassthroughDevices({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [
    ["clustering", "node-groups"],
    ["clustering", "server-groups"],
    ["clustering", "imports"],
    ["clustering", "baremetal"],
    ["clustering", "load-balancers"],
    ["clustering", "passthrough"],
  ]

  const [nodeGroupName, setNodeGroupName] = useText()
  const createNodeGroupAction = useAction(async () => {
    await createNodeGroup({
      body: { name: nodeGroupName },
      throwOnError: true,
    })
  }, invalidate)
  const removeNodeGroup = useAction(
    (id: string) => deleteNodeGroup({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [nodeGroupPick, setNodeGroupPick] = useState("")
  const [nodeId, setNodeId] = useText()
  const addNode = useAction(async () => {
    await addNodeToGroup({
      path: { id: nodeGroupPick },
      body: { id: nodeId },
      throwOnError: true,
    })
  }, invalidate)

  const [serverGroupName, setServerGroupName] = useText()
  const createServerGroupAction = useAction(async () => {
    await createServerGroup({
      body: { name: serverGroupName },
      throwOnError: true,
    })
  }, invalidate)
  const removeServerGroup = useAction(
    (id: string) => deleteServerGroup({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [serverGroupPick, setServerGroupPick] = useState("")
  const [serverId, setServerId] = useText()
  const addServer = useAction(async () => {
    await addServerToGroup({
      path: { id: serverGroupPick },
      body: { id: serverId },
      throwOnError: true,
    })
  }, invalidate)

  const [refreshTarget, setRefreshTarget] = useText()
  const refreshPassthrough = useAction(async () => {
    await refreshPassthroughDevices({
      path: { id: refreshTarget },
      throwOnError: true,
    })
  }, invalidate)

  const [importSourceId, setImportSourceId] = useState("")
  const setDiscovered = useAction(async () => {
    await setImportDiscovered({
      path: { id: importSourceId },
      body: { instances: [] },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.clustering.title")}
        description={t("admin.clustering.description")}
      />

      <Section
        title={t("admin.clustering.nodeGroups")}
        error={
          nodeGroups.error ??
          createNodeGroupAction.error ??
          removeNodeGroup.error ??
          addNode.error
        }
      >
        <FormRow
          submit={t("admin.clustering.createNodeGroup")}
          pending={createNodeGroupAction.isPending}
          onSubmit={() => createNodeGroupAction.mutate(undefined)}
        >
          <Field
            id="node-group-name"
            label={t("common.name")}
            value={nodeGroupName}
            onChange={setNodeGroupName}
            required
          />
        </FormRow>
        <FormRow
          submit={t("admin.clustering.addNode")}
          pending={addNode.isPending}
          onSubmit={() => addNode.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="node-group-pick"
              value={nodeGroupPick}
              onChange={setNodeGroupPick}
            >
              <SelectOption value="">
                {t("admin.clustering.pickGroup")}
              </SelectOption>
              {(nodeGroups.data ?? []).map((group) => (
                <SelectOption key={group.id} value={group.id}>
                  {group.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="node-group-node"
            label={t("admin.clustering.nodeId")}
            value={nodeId}
            onChange={setNodeId}
            required
          />
        </FormRow>
        <DataTable
          rows={nodeGroups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("admin.nav.section.nodes"),
              render: (row) => row.nodes.join(", "),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeNodeGroup.isPending}
                  onClick={() => removeNodeGroup.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.clustering.serverGroups")}
        error={
          serverGroups.error ??
          createServerGroupAction.error ??
          removeServerGroup.error ??
          addServer.error
        }
      >
        <FormRow
          submit={t("admin.clustering.createServerGroup")}
          pending={createServerGroupAction.isPending}
          onSubmit={() => createServerGroupAction.mutate(undefined)}
        >
          <Field
            id="server-group-name"
            label={t("common.name")}
            value={serverGroupName}
            onChange={setServerGroupName}
            required
          />
        </FormRow>
        <FormRow
          submit={t("admin.clustering.addServer")}
          pending={addServer.isPending}
          onSubmit={() => addServer.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="server-group-pick"
              value={serverGroupPick}
              onChange={setServerGroupPick}
            >
              <SelectOption value="">
                {t("admin.clustering.pickGroup")}
              </SelectOption>
              {(serverGroups.data ?? []).map((group) => (
                <SelectOption key={group.id} value={group.id}>
                  {group.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="server-group-server"
            label={t("admin.clustering.serverId")}
            value={serverId}
            onChange={setServerId}
            required
          />
        </FormRow>
        <DataTable
          rows={serverGroups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.members"),
              render: (row) => row.members.join(", "),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeServerGroup.isPending}
                  onClick={() => removeServerGroup.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.clustering.importSources")}
        error={imports.error ?? setDiscovered.error}
      >
        <FormRow
          submit={t("admin.clustering.markDiscovered")}
          pending={setDiscovered.isPending}
          onSubmit={() => setDiscovered.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="import-source-pick"
              value={importSourceId}
              onChange={setImportSourceId}
            >
              <SelectOption value="">
                {t("admin.clustering.pickSource")}
              </SelectOption>
              {(imports.data ?? []).map((source) => (
                <SelectOption key={source.id} value={source.id}>
                  {source.platform} {source.address}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
        </FormRow>
        <DataTable
          rows={imports.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            {
              header: t("admin.clustering.platform"),
              render: (row) => row.platform,
            },
            { header: t("common.address"), render: (row) => row.address },
            {
              header: t("admin.clustering.credentials"),
              render: (row) =>
                row.has_credentials
                  ? t("admin.clustering.stored")
                  : t("common.none"),
            },
            {
              header: t("admin.clustering.discovered"),
              render: (row) => row.discovered.length,
            },
          ]}
        />
      </Section>

      <Section title={t("admin.clustering.baremetal")} error={baremetal.error}>
        <DataTable
          rows={baremetal.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("admin.clustering.controller"),
              render: (row) => row.controller,
            },
            {
              header: t("common.address"),
              render: (row) => row.management_address,
            },
            {
              header: t("admin.clustering.hardware"),
              render: (row) => row.hardware,
            },
            {
              header: t("admin.clustering.health"),
              render: (row) => row.health,
            },
            {
              header: t("admin.clustering.power"),
              render: (row) =>
                row.powered_on
                  ? t("admin.clustering.on")
                  : t("admin.clustering.off"),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.clustering.loadBalancers")}
        error={balancers.error}
      >
        <DataTable
          rows={balancers.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.address"),
              render: (row) => `${row.address}:${row.port}`,
            },
            {
              header: t("admin.clustering.algorithm"),
              render: (row) => row.algorithm,
            },
            { header: t("admin.clustering.mode"), render: (row) => row.mode },
            {
              header: t("common.members"),
              render: (row) => row.members.length,
            },
            {
              header: t("admin.clustering.requests"),
              render: (row) => row.requests_per_second,
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.clustering.passthrough")}
        error={passthrough.error ?? refreshPassthrough.error}
      >
        <FormRow
          submit={t("admin.clustering.refreshDevices")}
          pending={refreshPassthrough.isPending}
          onSubmit={() => refreshPassthrough.mutate(refreshTarget)}
        >
          <Field
            id="passthrough-node"
            label={t("admin.clustering.nodeId")}
            value={refreshTarget}
            onChange={setRefreshTarget}
            required
          />
        </FormRow>
        <DataTable
          rows={passthrough.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("admin.clustering.kind"), render: (row) => row.kind },
            {
              header: t("admin.clustering.device"),
              render: (row) => `${row.vendor_id}:${row.product_id}`,
            },
            {
              header: t("admin.clustering.node"),
              render: (row) => row.node_id,
            },
            {
              header: t("admin.clustering.assigned"),
              render: (row) => row.assigned_to ?? "",
            },
            {
              header: t("admin.clustering.vga"),
              render: (row) =>
                row.vga_controller ? t("common.yes") : t("common.no"),
            },
          ]}
        />
      </Section>
    </div>
  )
}
