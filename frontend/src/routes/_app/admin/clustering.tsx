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
  const nodeGroups = useList(["clustering", "node-groups"], async () => {
    const { data } = await listNodeGroups({ throwOnError: true })

    return data ?? []
  })
  const serverGroups = useList(["clustering", "server-groups"], async () => {
    const { data } = await listServerGroups({ throwOnError: true })

    return data ?? []
  })
  const imports = useList(["clustering", "imports"], async () => {
    const { data } = await listImportSources({ throwOnError: true })

    return data ?? []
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

    return data ?? []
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
        title="Clustering"
        description="Node groups, server groups, imports, baremetal, load balancers, and passthrough devices."
      />

      <Section
        title="Node groups"
        error={
          nodeGroups.error ??
          createNodeGroupAction.error ??
          removeNodeGroup.error ??
          addNode.error
        }
      >
        <FormRow
          submit="Create node group"
          pending={createNodeGroupAction.isPending}
          onSubmit={() => createNodeGroupAction.mutate(undefined)}
        >
          <Field
            id="node-group-name"
            label="Name"
            value={nodeGroupName}
            onChange={setNodeGroupName}
            required
          />
        </FormRow>
        <FormRow
          submit="Add node"
          pending={addNode.isPending}
          onSubmit={() => addNode.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="node-group-pick"
              value={nodeGroupPick}
              onChange={setNodeGroupPick}
            >
              <SelectOption value="">Pick a group</SelectOption>
              {(nodeGroups.data ?? []).map((group) => (
                <SelectOption key={group.id} value={group.id}>
                  {group.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="node-group-node"
            label="Node id"
            value={nodeId}
            onChange={setNodeId}
            required
          />
        </FormRow>
        <DataTable
          rows={nodeGroups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Nodes", render: (row) => row.nodes.join(", ") },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeNodeGroup.isPending}
                  onClick={() => removeNodeGroup.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Server groups"
        error={
          serverGroups.error ??
          createServerGroupAction.error ??
          removeServerGroup.error ??
          addServer.error
        }
      >
        <FormRow
          submit="Create server group"
          pending={createServerGroupAction.isPending}
          onSubmit={() => createServerGroupAction.mutate(undefined)}
        >
          <Field
            id="server-group-name"
            label="Name"
            value={serverGroupName}
            onChange={setServerGroupName}
            required
          />
        </FormRow>
        <FormRow
          submit="Add server"
          pending={addServer.isPending}
          onSubmit={() => addServer.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="server-group-pick"
              value={serverGroupPick}
              onChange={setServerGroupPick}
            >
              <SelectOption value="">Pick a group</SelectOption>
              {(serverGroups.data ?? []).map((group) => (
                <SelectOption key={group.id} value={group.id}>
                  {group.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="server-group-server"
            label="Server id"
            value={serverId}
            onChange={setServerId}
            required
          />
        </FormRow>
        <DataTable
          rows={serverGroups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Members", render: (row) => row.members.join(", ") },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeServerGroup.isPending}
                  onClick={() => removeServerGroup.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Import sources"
        error={imports.error ?? setDiscovered.error}
      >
        <FormRow
          submit="Mark discovered empty"
          pending={setDiscovered.isPending}
          onSubmit={() => setDiscovered.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="import-source-pick"
              value={importSourceId}
              onChange={setImportSourceId}
            >
              <SelectOption value="">Pick a source</SelectOption>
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
            { header: "Platform", render: (row) => row.platform },
            { header: "Address", render: (row) => row.address },
            {
              header: "Credentials",
              render: (row) => (row.has_credentials ? "stored" : "none"),
            },
            {
              header: "Discovered",
              render: (row) => row.discovered.length,
            },
          ]}
        />
      </Section>

      <Section title="Baremetal" error={baremetal.error}>
        <DataTable
          rows={baremetal.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Controller", render: (row) => row.controller },
            { header: "Address", render: (row) => row.management_address },
            { header: "Hardware", render: (row) => row.hardware },
            { header: "Health", render: (row) => row.health },
            {
              header: "Power",
              render: (row) => (row.powered_on ? "on" : "off"),
            },
          ]}
        />
      </Section>

      <Section title="Load balancers" error={balancers.error}>
        <DataTable
          rows={balancers.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Address",
              render: (row) => `${row.address}:${row.port}`,
            },
            { header: "Algorithm", render: (row) => row.algorithm },
            { header: "Mode", render: (row) => row.mode },
            { header: "Members", render: (row) => row.members.length },
            {
              header: "Requests/s",
              render: (row) => row.requests_per_second,
            },
          ]}
        />
      </Section>

      <Section
        title="Passthrough devices"
        error={passthrough.error ?? refreshPassthrough.error}
      >
        <FormRow
          submit="Refresh node devices"
          pending={refreshPassthrough.isPending}
          onSubmit={() => refreshPassthrough.mutate(refreshTarget)}
        >
          <Field
            id="passthrough-node"
            label="Node id"
            value={refreshTarget}
            onChange={setRefreshTarget}
            required
          />
        </FormRow>
        <DataTable
          rows={passthrough.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Kind", render: (row) => row.kind },
            {
              header: "Device",
              render: (row) => `${row.vendor_id}:${row.product_id}`,
            },
            { header: "Node", render: (row) => row.node_id },
            { header: "Assigned", render: (row) => row.assigned_to ?? "" },
            {
              header: "VGA",
              render: (row) => (row.vga_controller ? "yes" : "no"),
            },
          ]}
        />
      </Section>
    </div>
  )
}
