import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { CircleSlash, Plus, RefreshCw, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  addNodeToGroup,
  addServerToGroup,
  type BaremetalView,
  createNodeGroup,
  createServerGroup,
  deleteNodeGroup,
  deleteServerGroup,
  type ImportSourceView,
  type LoadBalancerView,
  type NodeGroupView,
  type PassthroughView,
  refreshPassthroughDevices,
  type ServerGroupView,
  setImportDiscovered,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption, useText } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

const clusteringKeys = [
  ["clustering", "node-groups"],
  ["clustering", "server-groups"],
  ["clustering", "imports"],
  ["clustering", "baremetal"],
  ["clustering", "load-balancers"],
  ["clustering", "passthrough"],
] as const

export function AdminClusteringSections() {
  const queryClient = useQueryClient()
  const invalidate = () => {
    for (const queryKey of clusteringKeys) {
      void queryClient.invalidateQueries({ queryKey })
    }
  }

  const nodeGroupLookup = useQuery({
    queryKey: [...["clustering", "node-groups"], "lookup"],
    queryFn: () =>
      fetchPage<NodeGroupView>("/api/v1/node-groups", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })
  const serverGroupLookup = useQuery({
    queryKey: [...["clustering", "server-groups"], "lookup"],
    queryFn: () =>
      fetchPage<ServerGroupView>("/api/v1/server-groups", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })
  const importLookup = useQuery({
    queryKey: [...["clustering", "imports"], "lookup"],
    queryFn: () =>
      fetchPage<ImportSourceView>("/api/v1/imports", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })

  const [creatingNodeGroup, setCreatingNodeGroup] = useState(false)
  const [nodeGroupName, setNodeGroupName] = useText()
  const createNodeGroupAction = useMutation({
    mutationFn: async () => {
      await createNodeGroup({
        body: { name: nodeGroupName },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingNodeGroup(false)
      setNodeGroupName("")
      invalidate()
    },
  })

  const [addingNodeToGroup, setAddingNodeToGroup] = useState(false)
  const [nodeGroupPick, setNodeGroupPick] = useState("")
  const [nodeId, setNodeId] = useText()
  const addNode = useMutation({
    mutationFn: async () => {
      await addNodeToGroup({
        path: { id: nodeGroupPick },
        body: { id: nodeId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setAddingNodeToGroup(false)
      setNodeGroupPick("")
      setNodeId("")
      invalidate()
    },
  })

  const [deletingNodeGroup, setDeletingNodeGroup] =
    useState<NodeGroupView | null>(null)
  const removeNodeGroup = useMutation({
    mutationFn: async (id: string) => {
      await deleteNodeGroup({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeletingNodeGroup(null)
      invalidate()
    },
  })

  const [creatingServerGroup, setCreatingServerGroup] = useState(false)
  const [serverGroupName, setServerGroupName] = useText()
  const createServerGroupAction = useMutation({
    mutationFn: async () => {
      await createServerGroup({
        body: { name: serverGroupName },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingServerGroup(false)
      setServerGroupName("")
      invalidate()
    },
  })

  const [addingServerToGroup, setAddingServerToGroup] = useState(false)
  const [serverGroupPick, setServerGroupPick] = useState("")
  const [serverId, setServerId] = useText()
  const addServer = useMutation({
    mutationFn: async () => {
      await addServerToGroup({
        path: { id: serverGroupPick },
        body: { id: serverId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setAddingServerToGroup(false)
      setServerGroupPick("")
      setServerId("")
      invalidate()
    },
  })

  const [deletingServerGroup, setDeletingServerGroup] =
    useState<ServerGroupView | null>(null)
  const removeServerGroup = useMutation({
    mutationFn: async (id: string) => {
      await deleteServerGroup({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeletingServerGroup(null)
      invalidate()
    },
  })

  const [markingDiscovered, setMarkingDiscovered] = useState(false)
  const [importSourceId, setImportSourceId] = useState("")
  const setDiscovered = useMutation({
    mutationFn: async () => {
      await setImportDiscovered({
        path: { id: importSourceId },
        body: { instances: [] },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMarkingDiscovered(false)
      setImportSourceId("")
      invalidate()
    },
  })

  const [refreshingPassthrough, setRefreshingPassthrough] = useState(false)
  const [refreshTarget, setRefreshTarget] = useText()
  const refreshPassthrough = useMutation({
    mutationFn: async () => {
      await refreshPassthroughDevices({
        path: { id: refreshTarget },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setRefreshingPassthrough(false)
      setRefreshTarget("")
      invalidate()
    },
  })

  const failure =
    createNodeGroupAction.error ??
    removeNodeGroup.error ??
    addNode.error ??
    createServerGroupAction.error ??
    removeServerGroup.error ??
    addServer.error ??
    setDiscovered.error ??
    refreshPassthrough.error

  const nodeGroupColumns = useMemo<
    ColumnDef<DataGridFeatures, NodeGroupView>[]
  >(
    () =>
      tableColumns<NodeGroupView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "nodes",
          title: "Nodes",
          cell: (row) => row.nodes.join(", "),
        },
      ]),
    [],
  )

  const serverGroupColumns = useMemo<
    ColumnDef<DataGridFeatures, ServerGroupView>[]
  >(
    () =>
      tableColumns<ServerGroupView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "members",
          title: "Members",
          cell: (row) => row.members.join(", "),
        },
      ]),
    [],
  )

  const importColumns = useMemo<
    ColumnDef<DataGridFeatures, ImportSourceView>[]
  >(
    () =>
      tableColumns<ImportSourceView>([
        {
          id: "platform",
          accessorKey: "platform",
          title: "Platform",
          cell: (row) => row.platform,
          primary: true,
          sorting: true,
        },
        {
          id: "address",
          accessorKey: "address",
          title: "Address",
          cell: (row) => row.address,
        },
        {
          id: "credentials",
          title: "Credentials",
          cell: (row) => (row.has_credentials ? "stored" : "none"),
        },
        {
          id: "discovered",
          title: "Discovered",
          cell: (row) => row.discovered.length,
        },
      ]),
    [],
  )

  const baremetalColumns = useMemo<
    ColumnDef<DataGridFeatures, BaremetalView>[]
  >(
    () =>
      tableColumns<BaremetalView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => row.name,
          primary: true,
          sorting: true,
        },
        {
          id: "controller",
          accessorKey: "controller",
          title: "Controller",
          cell: (row) => row.controller,
        },
        {
          id: "address",
          title: "Address",
          cell: (row) => row.management_address,
        },
        {
          id: "hardware",
          accessorKey: "hardware",
          title: "Hardware",
          cell: (row) => row.hardware,
        },
        {
          id: "health",
          accessorKey: "health",
          title: "Health",
          cell: (row) => row.health,
        },
        {
          id: "power",
          title: "Power",
          cell: (row) => (row.powered_on ? "on" : "off"),
        },
      ]),
    [],
  )

  const balancerColumns = useMemo<
    ColumnDef<DataGridFeatures, LoadBalancerView>[]
  >(
    () =>
      tableColumns<LoadBalancerView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => row.name,
          primary: true,
          sorting: true,
        },
        {
          id: "address",
          title: "Address",
          cell: (row) => `${row.address}:${row.port}`,
        },
        {
          id: "algorithm",
          accessorKey: "algorithm",
          title: "Algorithm",
          cell: (row) => row.algorithm,
        },
        {
          id: "mode",
          accessorKey: "mode",
          title: "Mode",
          cell: (row) => row.mode,
        },
        {
          id: "members",
          title: "Members",
          cell: (row) => row.members.length,
        },
        {
          id: "requests",
          title: "Requests/s",
          cell: (row) => row.requests_per_second,
        },
      ]),
    [],
  )

  const passthroughColumns = useMemo<
    ColumnDef<DataGridFeatures, PassthroughView>[]
  >(
    () =>
      tableColumns<PassthroughView>([
        {
          id: "kind",
          accessorKey: "kind",
          title: "Kind",
          cell: (row) => row.kind,
          primary: true,
          sorting: true,
        },
        {
          id: "device",
          title: "Device",
          cell: (row) => `${row.vendor_id}:${row.product_id}`,
        },
        {
          id: "node",
          title: "Node",
          cell: (row) => row.node_id,
        },
        {
          id: "assigned",
          title: "Assigned",
          cell: (row) => row.assigned_to ?? "",
        },
        {
          id: "vga",
          title: "VGA",
          cell: (row) => (row.vga_controller ? "yes" : "no"),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Node groups"
        description="Groups of nodes that schedule together."
        columns={nodeGroupColumns}
        getRowId={(group) => group.id}
        getRowLabel={(group) => group.name}
        queryKey={["clustering", "node-groups"]}
        query={(request) =>
          fetchPage<NodeGroupView>("/api/v1/node-groups", request)
        }
        searchPlaceholder="Search node groups…"
        rowActions={(group) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeNodeGroup.isPending,
              onSelect: () => setDeletingNodeGroup(group),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add node group",
            icon: Plus,
            onClick: () => {
              setNodeGroupName("")
              setCreatingNodeGroup(true)
            },
          },
          {
            label: "Add node",
            icon: Plus,
            variant: "outline",
            onClick: () => {
              setNodeGroupPick("")
              setNodeId("")
              setAddingNodeToGroup(true)
            },
          },
        ]}
      />

      <ResourceTable
        title="Server groups"
        description="Groups of servers managed as a unit."
        columns={serverGroupColumns}
        getRowId={(group) => group.id}
        getRowLabel={(group) => group.name}
        queryKey={["clustering", "server-groups"]}
        query={(request) =>
          fetchPage<ServerGroupView>("/api/v1/server-groups", request)
        }
        searchPlaceholder="Search server groups…"
        rowActions={(group) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeServerGroup.isPending,
              onSelect: () => setDeletingServerGroup(group),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add server group",
            icon: Plus,
            onClick: () => {
              setServerGroupName("")
              setCreatingServerGroup(true)
            },
          },
          {
            label: "Add server",
            icon: Plus,
            variant: "outline",
            onClick: () => {
              setServerGroupPick("")
              setServerId("")
              setAddingServerToGroup(true)
            },
          },
        ]}
      />

      <ResourceTable
        title="Import sources"
        description="Platforms the panel can discover instances from."
        columns={importColumns}
        getRowId={(source) => source.id}
        queryKey={["clustering", "imports"]}
        query={(request) =>
          fetchPage<ImportSourceView>("/api/v1/imports", request)
        }
        searchPlaceholder="Search import sources…"
        filters={[
          { key: "platform", label: "Platform", type: "text" },
          { key: "address", label: "Address", type: "text" },
          { key: "has_credentials", label: "Credentials", type: "text" },
          { key: "discovered", label: "Discovered", type: "text" },
        ]}
        showRowActions={false}
        actions={[
          {
            label: "Mark discovered empty",
            icon: CircleSlash,
            onClick: () => {
              setImportSourceId("")
              setMarkingDiscovered(true)
            },
          },
        ]}
      />

      <ResourceTable
        title="Baremetal"
        description="Physical servers managed through the panel."
        columns={baremetalColumns}
        getRowId={(server) => server.id}
        queryKey={["clustering", "baremetal"]}
        query={(request) =>
          fetchPage<BaremetalView>("/api/v1/baremetal", request)
        }
        searchPlaceholder="Search baremetal servers…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "controller", label: "Controller", type: "text" },
          { key: "management_address", label: "Address", type: "text" },
          { key: "hardware", label: "Hardware", type: "text" },
          { key: "health", label: "Health", type: "text" },
          { key: "powered_on", label: "Power", type: "text" },
        ]}
        showRowActions={false}
      />

      <ResourceTable
        title="Load balancers"
        description="Balanced listeners and their members."
        columns={balancerColumns}
        getRowId={(balancer) => balancer.id}
        queryKey={["clustering", "load-balancers"]}
        query={(request) =>
          fetchPage<LoadBalancerView>("/api/v1/load-balancers", request)
        }
        searchPlaceholder="Search load balancers…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "address", label: "Address", type: "text" },
          { key: "algorithm", label: "Algorithm", type: "text" },
          { key: "mode", label: "Mode", type: "text" },
          { key: "members", label: "Members", type: "text" },
          { key: "requests_per_second", label: "Requests", type: "text" },
        ]}
        showRowActions={false}
      />

      <ResourceTable
        title="Passthrough devices"
        description="Devices reported by nodes for VM passthrough."
        columns={passthroughColumns}
        getRowId={(device) => device.id}
        queryKey={["clustering", "passthrough"]}
        query={(request) =>
          fetchPage<PassthroughView>("/api/v1/passthrough", request)
        }
        searchPlaceholder="Search passthrough devices…"
        filters={[
          { key: "kind", label: "Kind", type: "text" },
          { key: "vendor_id", label: "Device", type: "text" },
          { key: "product_id", label: "Product", type: "text" },
          { key: "node_id", label: "Node", type: "text" },
          { key: "assigned_to", label: "Assigned", type: "text" },
          { key: "vga_controller", label: "VGA", type: "text" },
        ]}
        showRowActions={false}
        actions={[
          {
            label: "Refresh node devices",
            icon: RefreshCw,
            onClick: () => {
              setRefreshTarget("")
              setRefreshingPassthrough(true)
            },
          },
        ]}
      />

      <FormSheet
        open={creatingNodeGroup}
        onOpenChange={setCreatingNodeGroup}
        title="Add node group"
        description="Create a group of nodes that schedule together."
        submitLabel="Create node group"
        pending={createNodeGroupAction.isPending}
        error={createNodeGroupAction.error}
        onSubmit={() => createNodeGroupAction.mutate()}
      >
        <Field
          id="node-group-name"
          label="Name"
          value={nodeGroupName}
          onChange={setNodeGroupName}
          required
        />
      </FormSheet>

      <FormSheet
        open={addingNodeToGroup}
        onOpenChange={setAddingNodeToGroup}
        title="Add node to group"
        description="Add a node to a node group."
        submitLabel="Add node"
        pending={addNode.isPending}
        error={addNode.error}
        onSubmit={() => addNode.mutate()}
      >
        <Field id="node-group-pick" label="Group">
          <SelectInput
            id="node-group-pick"
            value={nodeGroupPick}
            onChange={setNodeGroupPick}
          >
            <SelectOption value="">Pick a group</SelectOption>
            {(nodeGroupLookup.data ?? []).map((group) => (
              <SelectOption key={group.id} value={group.id}>
                {group.name}
              </SelectOption>
            ))}
          </SelectInput>
        </Field>
        <Field
          id="node-group-node"
          label="Node id"
          value={nodeId}
          onChange={setNodeId}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingServerGroup}
        onOpenChange={setCreatingServerGroup}
        title="Add server group"
        description="Create a group of servers managed as a unit."
        submitLabel="Create server group"
        pending={createServerGroupAction.isPending}
        error={createServerGroupAction.error}
        onSubmit={() => createServerGroupAction.mutate()}
      >
        <Field
          id="server-group-name"
          label="Name"
          value={serverGroupName}
          onChange={setServerGroupName}
          required
        />
      </FormSheet>

      <FormSheet
        open={addingServerToGroup}
        onOpenChange={setAddingServerToGroup}
        title="Add server to group"
        description="Add a server to a server group."
        submitLabel="Add server"
        pending={addServer.isPending}
        error={addServer.error}
        onSubmit={() => addServer.mutate()}
      >
        <Field id="server-group-pick" label="Group">
          <SelectInput
            id="server-group-pick"
            value={serverGroupPick}
            onChange={setServerGroupPick}
          >
            <SelectOption value="">Pick a group</SelectOption>
            {(serverGroupLookup.data ?? []).map((group) => (
              <SelectOption key={group.id} value={group.id}>
                {group.name}
              </SelectOption>
            ))}
          </SelectInput>
        </Field>
        <Field
          id="server-group-server"
          label="Server id"
          value={serverId}
          onChange={setServerId}
          required
        />
      </FormSheet>

      <FormSheet
        open={markingDiscovered}
        onOpenChange={setMarkingDiscovered}
        title="Mark discovered empty"
        description="Clear the discovered instances of an import source."
        submitLabel="Mark discovered empty"
        pending={setDiscovered.isPending}
        error={setDiscovered.error}
        onSubmit={() => setDiscovered.mutate()}
      >
        <Field id="import-source-pick" label="Source">
          <SelectInput
            id="import-source-pick"
            value={importSourceId}
            onChange={setImportSourceId}
          >
            <SelectOption value="">Pick a source</SelectOption>
            {(importLookup.data ?? []).map((source) => (
              <SelectOption key={source.id} value={source.id}>
                {source.platform} {source.address}
              </SelectOption>
            ))}
          </SelectInput>
        </Field>
      </FormSheet>

      <FormSheet
        open={refreshingPassthrough}
        onOpenChange={setRefreshingPassthrough}
        title="Refresh node devices"
        description="Ask a node to report its passthrough devices again."
        submitLabel="Refresh node devices"
        pending={refreshPassthrough.isPending}
        error={refreshPassthrough.error}
        onSubmit={() => refreshPassthrough.mutate()}
      >
        <Field
          id="passthrough-node"
          label="Node id"
          value={refreshTarget}
          onChange={setRefreshTarget}
          required
        />
      </FormSheet>

      <ConfirmDialog
        open={deletingNodeGroup !== null}
        onOpenChange={(open) => !open && setDeletingNodeGroup(null)}
        title="Delete node group"
        description={
          <>
            Delete {deletingNodeGroup?.name}? Nodes in it keep their
            configuration.
          </>
        }
        confirmLabel="Delete"
        pending={removeNodeGroup.isPending}
        onConfirm={() => {
          if (deletingNodeGroup) {
            removeNodeGroup.mutate(deletingNodeGroup.id)
          }
        }}
      />

      <ConfirmDialog
        open={deletingServerGroup !== null}
        onOpenChange={(open) => !open && setDeletingServerGroup(null)}
        title="Delete server group"
        description={
          <>
            Delete {deletingServerGroup?.name}? Servers in it keep their
            configuration.
          </>
        }
        confirmLabel="Delete"
        pending={removeServerGroup.isPending}
        onConfirm={() => {
          if (deletingServerGroup) {
            removeServerGroup.mutate(deletingServerGroup.id)
          }
        }}
      />
    </div>
  )
}
