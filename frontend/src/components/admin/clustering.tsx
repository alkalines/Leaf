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
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption, useText } from "@/features/admin/kit"
import { fetchArrayPage, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { ErrorAlert } from "./common"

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
      fetchArrayPage<NodeGroupView>(
        "/api/v1/node-groups",
        { page: 1, perPage: 100 },
        (group) => group.name,
      ).then((page) => page.data),
  })
  const serverGroupLookup = useQuery({
    queryKey: [...["clustering", "server-groups"], "lookup"],
    queryFn: () =>
      fetchArrayPage<ServerGroupView>(
        "/api/v1/server-groups",
        { page: 1, perPage: 100 },
        (group) => group.name,
      ).then((page) => page.data),
  })
  const importLookup = useQuery({
    queryKey: [...["clustering", "imports"], "lookup"],
    queryFn: () =>
      fetchArrayPage<ImportSourceView>(
        "/api/v1/imports",
        { page: 1, perPage: 100 },
        (source) => `${source.platform} ${source.address}`,
      ).then((page) => page.data),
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
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "nodes",
        header: ({ column }) => (
          <DataGridColumnHeader title="Nodes" column={column} visibility />
        ),
        cell: ({ row }) => row.original.nodes.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const serverGroupColumns = useMemo<
    ColumnDef<DataGridFeatures, ServerGroupView>[]
  >(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "members",
        header: ({ column }) => (
          <DataGridColumnHeader title="Members" column={column} visibility />
        ),
        cell: ({ row }) => row.original.members.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const importColumns = useMemo<
    ColumnDef<DataGridFeatures, ImportSourceView>[]
  >(
    () => [
      {
        accessorKey: "platform",
        id: "platform",
        header: ({ column }) => (
          <DataGridColumnHeader title="Platform" column={column} visibility />
        ),
        cell: ({ row }) => row.original.platform,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "address",
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => row.original.address,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "credentials",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Credentials"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => (row.original.has_credentials ? "stored" : "none"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "discovered",
        header: ({ column }) => (
          <DataGridColumnHeader title="Discovered" column={column} visibility />
        ),
        cell: ({ row }) => row.original.discovered.length,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const baremetalColumns = useMemo<
    ColumnDef<DataGridFeatures, BaremetalView>[]
  >(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => row.original.name,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "controller",
        id: "controller",
        header: ({ column }) => (
          <DataGridColumnHeader title="Controller" column={column} visibility />
        ),
        cell: ({ row }) => row.original.controller,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => row.original.management_address,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "hardware",
        id: "hardware",
        header: ({ column }) => (
          <DataGridColumnHeader title="Hardware" column={column} visibility />
        ),
        cell: ({ row }) => row.original.hardware,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "health",
        id: "health",
        header: ({ column }) => (
          <DataGridColumnHeader title="Health" column={column} visibility />
        ),
        cell: ({ row }) => row.original.health,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "power",
        header: ({ column }) => (
          <DataGridColumnHeader title="Power" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.powered_on ? "on" : "off"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const balancerColumns = useMemo<
    ColumnDef<DataGridFeatures, LoadBalancerView>[]
  >(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => row.original.name,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => `${row.original.address}:${row.original.port}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "algorithm",
        id: "algorithm",
        header: ({ column }) => (
          <DataGridColumnHeader title="Algorithm" column={column} visibility />
        ),
        cell: ({ row }) => row.original.algorithm,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "mode",
        id: "mode",
        header: ({ column }) => (
          <DataGridColumnHeader title="Mode" column={column} visibility />
        ),
        cell: ({ row }) => row.original.mode,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "members",
        header: ({ column }) => (
          <DataGridColumnHeader title="Members" column={column} visibility />
        ),
        cell: ({ row }) => row.original.members.length,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "requests",
        header: ({ column }) => (
          <DataGridColumnHeader title="Requests/s" column={column} visibility />
        ),
        cell: ({ row }) => row.original.requests_per_second,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const passthroughColumns = useMemo<
    ColumnDef<DataGridFeatures, PassthroughView>[]
  >(
    () => [
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "device",
        header: ({ column }) => (
          <DataGridColumnHeader title="Device" column={column} visibility />
        ),
        cell: ({ row }) =>
          `${row.original.vendor_id}:${row.original.product_id}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "node",
        header: ({ column }) => (
          <DataGridColumnHeader title="Node" column={column} visibility />
        ),
        cell: ({ row }) => row.original.node_id,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "assigned",
        header: ({ column }) => (
          <DataGridColumnHeader title="Assigned" column={column} visibility />
        ),
        cell: ({ row }) => row.original.assigned_to ?? "",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "vga",
        header: ({ column }) => (
          <DataGridColumnHeader title="VGA" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.vga_controller ? "yes" : "no"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
          fetchArrayPage<NodeGroupView>(
            "/api/v1/node-groups",
            request,
            (group) => group.name,
          )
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
          fetchArrayPage<ServerGroupView>(
            "/api/v1/server-groups",
            request,
            (group) => group.name,
          )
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
          fetchArrayPage<ImportSourceView>(
            "/api/v1/imports",
            request,
            (source) => `${source.platform} ${source.address}`,
          )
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
          fetchArrayPage<PassthroughView>(
            "/api/v1/passthrough",
            request,
            (device) =>
              `${device.kind} ${device.vendor_id} ${device.product_id}`,
          )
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-group-pick">Group</Label>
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
        </div>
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-group-pick">Group</Label>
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
        </div>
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="import-source-pick">Source</Label>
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
        </div>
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

      <AlertDialog
        open={deletingNodeGroup !== null}
        onOpenChange={(open) => !open && setDeletingNodeGroup(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete node group</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingNodeGroup?.name}? Nodes in it keep their
              configuration.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeNodeGroup.isPending}
              onClick={() => {
                if (deletingNodeGroup) {
                  removeNodeGroup.mutate(deletingNodeGroup.id)
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingServerGroup !== null}
        onOpenChange={(open) => !open && setDeletingServerGroup(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete server group</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingServerGroup?.name}? Servers in it keep their
              configuration.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeServerGroup.isPending}
              onClick={() => {
                if (deletingServerGroup) {
                  removeServerGroup.mutate(deletingServerGroup.id)
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
