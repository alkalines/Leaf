import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import {
  Check,
  Globe,
  Link2,
  Network,
  Pencil,
  Plus,
  Trash2,
} from "lucide-react"
import { useMemo, useState } from "react"
import {
  addPoolAddress,
  addPoolAddressRange,
  addSecurityRule,
  addVpcSubnet,
  allocateIp,
  attachVpcServer,
  createIpPool,
  createIpv6Subnet,
  createSecurityGroup,
  createVpc,
  createVpcNat,
  deleteSecurityGroup,
  deleteVpc,
  type IpPoolView,
  type Ipv6SubnetView,
  listPoolAddresses,
  type PoolIpView,
  requestVpcPeering,
  type SecurityGroupView,
  setPoolPtr,
  type VpcView,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { AdminDnsSections } from "@/components/admin/dns-sections"
import { requireAdminPermission } from "@/components/admin/guard"
import { hasPermission } from "@/components/admin/permissions"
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
import { Badge } from "@/components/ui/badge"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption, useText } from "@/features/admin/kit"
import {
  fetchPage,
  filterItems,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/admin/network")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "network list",
      "ip-pool list",
      "dns list",
    ])
  },
  component: NetworkScreen,
})

function NetworkScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canDns = account ? hasPermission(account, "dns list") : false

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["network", "pools"] })
    void queryClient.invalidateQueries({ queryKey: ["network", "ipv6"] })
    void queryClient.invalidateQueries({ queryKey: ["network", "vpcs"] })
    void queryClient.invalidateQueries({ queryKey: ["network", "groups"] })
    void queryClient.invalidateQueries({
      queryKey: ["network", "pool-addresses"],
    })
  }

  const [selectedPool, setSelectedPool] = useState("")

  const vpcLookup = useQuery({
    queryKey: [...["network", "vpcs"], "lookup"],
    queryFn: () =>
      fetchPage<VpcView>("/api/v1/vpcs", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })
  const groupLookup = useQuery({
    queryKey: [...["network", "groups"], "lookup"],
    queryFn: () =>
      fetchPage<SecurityGroupView>("/api/v1/security-groups", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })

  const [creatingPool, setCreatingPool] = useState(false)
  const [poolName, setPoolName] = useText()
  const [poolFamily, setPoolFamily] = useState("ipv4")
  const [poolCidr, setPoolCidr] = useText()
  const [poolGateway, setPoolGateway] = useText()
  const [poolDns1, setPoolDns1] = useText()
  const [poolDns2, setPoolDns2] = useText()
  const [poolNodes, setPoolNodes] = useText()
  const [poolServerGroups, setPoolServerGroups] = useText()
  const [poolEntryMode, setPoolEntryMode] = useState("range")
  const [poolFirstIp, setPoolFirstIp] = useText()
  const [poolLastIp, setPoolLastIp] = useText()
  const [poolManualIp, setPoolManualIp] = useText()
  const createPool = useMutation({
    mutationFn: async () => {
      if (poolFamily === "ipv6") {
        await createIpv6Subnet({
          body: { cidr: poolCidr, gateway: poolGateway },
          throwOnError: true,
        })
        return
      }

      const { data: created } = await createIpPool({
        body: {
          name: poolName,
          cidr: poolCidr,
          gateway: poolGateway,
          dns_servers: [poolDns1, poolDns2]
            .map((server) => server.trim())
            .filter((server) => server !== ""),
          nodes: poolNodes
            .split(",")
            .map((id) => id.trim())
            .filter((id) => id !== ""),
          server_groups: poolServerGroups
            .split(",")
            .map((id) => id.trim())
            .filter((id) => id !== ""),
        },
        throwOnError: true,
      })

      if (created === undefined) {
        return
      }

      if (
        poolEntryMode === "range" &&
        poolFirstIp.trim() !== "" &&
        poolLastIp.trim() !== ""
      ) {
        await addPoolAddressRange({
          path: { id: created.id },
          body: { first: poolFirstIp.trim(), last: poolLastIp.trim() },
          throwOnError: true,
        })
      }

      if (poolEntryMode === "manual" && poolManualIp.trim() !== "") {
        await addPoolAddress({
          path: { id: created.id },
          body: { address: poolManualIp.trim() },
          throwOnError: true,
        })
      }
    },
    onSuccess: () => {
      setCreatingPool(false)
      invalidate()
    },
  })

  const [creatingAddress, setCreatingAddress] = useState(false)
  const [addressValue, setAddressValue] = useText()
  const addAddress = useMutation({
    mutationFn: async () => {
      await addPoolAddress({
        path: { id: selectedPool },
        body: { address: addressValue },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingAddress(false)
      invalidate()
    },
  })

  const [creatingRange, setCreatingRange] = useState(false)
  const [rangeFirst, setRangeFirst] = useText()
  const [rangeLast, setRangeLast] = useText()
  const addRange = useMutation({
    mutationFn: async () => {
      await addPoolAddressRange({
        path: { id: selectedPool },
        body: { first: rangeFirst.trim(), last: rangeLast.trim() },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingRange(false)
      invalidate()
    },
  })

  const [creatingAllocate, setCreatingAllocate] = useState(false)
  const [allocateServer, setAllocateServer] = useText()
  const allocate = useMutation({
    mutationFn: async () => {
      await allocateIp({
        path: { id: selectedPool },
        body: { server_id: allocateServer },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingAllocate(false)
      invalidate()
    },
  })

  const [creatingPtr, setCreatingPtr] = useState(false)
  const [ptrAddress, setPtrAddress] = useText()
  const [ptrName, setPtrName] = useText()
  const setPtr = useMutation({
    mutationFn: async () => {
      await setPoolPtr({
        path: { id: selectedPool },
        body: { address: ptrAddress, ptr: ptrName },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingPtr(false)
      invalidate()
    },
  })

  const [creatingVpc, setCreatingVpc] = useState(false)
  const [vpcName, setVpcName] = useText()
  const [vpcGroup, setVpcGroup] = useText()
  const createVpcAction = useMutation({
    mutationFn: async () => {
      await createVpc({
        body: { name: vpcName, server_group_id: vpcGroup },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingVpc(false)
      invalidate()
    },
  })
  const [deletingVpc, setDeletingVpc] = useState<VpcView | null>(null)
  const removeVpc = useMutation({
    mutationFn: (id: string) => deleteVpc({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeletingVpc(null)
      invalidate()
    },
  })

  const [creatingSubnet, setCreatingSubnet] = useState(false)
  const [subnetVpc, setSubnetVpc] = useState("")
  const [vpcSubnetCidr, setVpcSubnetCidr] = useText()
  const [vpcSubnetGateway, setVpcSubnetGateway] = useText()
  const addVpcSubnetAction = useMutation({
    mutationFn: async () => {
      await addVpcSubnet({
        path: { id: subnetVpc },
        body: { cidr: vpcSubnetCidr, gateway: vpcSubnetGateway },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingSubnet(false)
      invalidate()
    },
  })

  const [creatingAttach, setCreatingAttach] = useState(false)
  const [attachVpcId, setAttachVpcId] = useState("")
  const [attachServer, setAttachServer] = useText()
  const attachServerAction = useMutation({
    mutationFn: async () => {
      await attachVpcServer({
        path: { id: attachVpcId },
        body: { server_id: attachServer },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingAttach(false)
      invalidate()
    },
  })

  const [creatingNat, setCreatingNat] = useState(false)
  const [natVpcId, setNatVpcId] = useState("")
  const [natSubnet, setNatSubnet] = useText()
  const createNatAction = useMutation({
    mutationFn: async () => {
      await createVpcNat({
        path: { id: natVpcId },
        body: { subnet_id: natSubnet },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingNat(false)
      invalidate()
    },
  })

  const [creatingPeering, setCreatingPeering] = useState(false)
  const [peerRequester, setPeerRequester] = useText()
  const [peerTarget, setPeerTarget] = useText()
  const requestPeering = useMutation({
    mutationFn: async () => {
      await requestVpcPeering({
        body: { requester: peerRequester, target: peerTarget },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingPeering(false)
      invalidate()
    },
  })

  const [creatingGroup, setCreatingGroup] = useState(false)
  const [groupName, setGroupName] = useText()
  const createGroup = useMutation({
    mutationFn: async () => {
      await createSecurityGroup({
        body: { name: groupName },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingGroup(false)
      invalidate()
    },
  })
  const [deletingGroup, setDeletingGroup] = useState<SecurityGroupView | null>(
    null,
  )
  const removeGroup = useMutation({
    mutationFn: (id: string) =>
      deleteSecurityGroup({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeletingGroup(null)
      invalidate()
    },
  })

  const [creatingRule, setCreatingRule] = useState(false)
  const [ruleGroup, setRuleGroup] = useState("")
  const [ruleCidr, setRuleCidr] = useText("0.0.0.0/0")
  const [ruleProtocol, setRuleProtocol] = useText("tcp")
  const [ruleMin, setRuleMin] = useText("22")
  const [ruleMax, setRuleMax] = useText("22")
  const addRule = useMutation({
    mutationFn: async () => {
      await addSecurityRule({
        path: { id: ruleGroup },
        body: {
          allow: true,
          cidr: ruleCidr,
          direction: "ingress",
          port_min: Number(ruleMin),
          port_max: Number(ruleMax),
          protocol: ruleProtocol,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingRule(false)
      invalidate()
    },
  })

  const loadPoolAddresses = async (request: PageRequest) => {
    const { data } = await listPoolAddresses({
      path: { id: selectedPool },
      throwOnError: true,
    })
    const rows = filterItems(data?.data ?? [], request.filter)
    const term = (request.search ?? "").trim().toLowerCase()
    const matches =
      term === ""
        ? rows
        : rows.filter((row) =>
            [row.address, row.state, row.server_id ?? "", row.ptr ?? ""].some(
              (value) => value.toLowerCase().includes(term),
            ),
          )
    const start = (request.page - 1) * request.perPage

    return {
      data: matches.slice(start, start + request.perPage),
      meta: {
        page: request.page,
        per_page: request.perPage,
        total: matches.length,
      },
    }
  }

  const poolColumns = useMemo<ColumnDef<DataGridFeatures, IpPoolView>[]>(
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
        accessorKey: "cidr",
        id: "cidr",
        header: ({ column }) => (
          <DataGridColumnHeader title="CIDR" column={column} visibility />
        ),
        cell: ({ row }) => row.original.cidr,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "gateway",
        id: "gateway",
        header: ({ column }) => (
          <DataGridColumnHeader title="Gateway" column={column} visibility />
        ),
        cell: ({ row }) => row.original.gateway,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "netmask",
        id: "netmask",
        header: ({ column }) => (
          <DataGridColumnHeader title="Netmask" column={column} visibility />
        ),
        cell: ({ row }) => row.original.netmask,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "nameservers",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Nameservers"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.dns_servers.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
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
      {
        accessorKey: "address_count",
        id: "addresses",
        header: ({ column }) => (
          <DataGridColumnHeader title="Addresses" column={column} visibility />
        ),
        cell: ({ row }) => row.original.address_count,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const addressColumns = useMemo<ColumnDef<DataGridFeatures, PoolIpView>[]>(
    () => [
      {
        accessorKey: "address",
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => row.original.address,
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "state",
        header: ({ column }) => (
          <DataGridColumnHeader title="State" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge
            variant={row.original.state === "free" ? "outline" : "default"}
          >
            {row.original.state}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "primary",
        header: ({ column }) => (
          <DataGridColumnHeader title="Primary" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.primary ? "yes" : ""),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "server",
        header: ({ column }) => (
          <DataGridColumnHeader title="Server" column={column} visibility />
        ),
        cell: ({ row }) => row.original.server_id ?? "",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "ptr",
        header: ({ column }) => (
          <DataGridColumnHeader title="PTR" column={column} visibility />
        ),
        cell: ({ row }) => row.original.ptr ?? "",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const subnetColumns = useMemo<ColumnDef<DataGridFeatures, Ipv6SubnetView>[]>(
    () => [
      {
        accessorKey: "cidr",
        id: "cidr",
        header: ({ column }) => (
          <DataGridColumnHeader title="CIDR" column={column} visibility />
        ),
        cell: ({ row }) => row.original.cidr,
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "gateway",
        id: "gateway",
        header: ({ column }) => (
          <DataGridColumnHeader title="Gateway" column={column} visibility />
        ),
        cell: ({ row }) => row.original.gateway,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "allocated",
        id: "allocated",
        header: ({ column }) => (
          <DataGridColumnHeader title="Allocated" column={column} visibility />
        ),
        cell: ({ row }) => row.original.allocated,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const vpcColumns = useMemo<ColumnDef<DataGridFeatures, VpcView>[]>(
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
        accessorKey: "owner_id",
        id: "owner",
        header: ({ column }) => (
          <DataGridColumnHeader title="Owner" column={column} visibility />
        ),
        cell: ({ row }) => row.original.owner_id,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "server_group_id",
        id: "group",
        header: ({ column }) => (
          <DataGridColumnHeader title="Group" column={column} visibility />
        ),
        cell: ({ row }) => row.original.server_group_id,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "subnets",
        header: ({ column }) => (
          <DataGridColumnHeader title="Subnets" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.subnets.map((subnet) => subnet.cidr).join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const groupColumns = useMemo<
    ColumnDef<DataGridFeatures, SecurityGroupView>[]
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
        id: "rules",
        header: ({ column }) => (
          <DataGridColumnHeader title="Rules" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.rules
            .map(
              (rule) =>
                `${rule.direction} ${rule.protocol} ${rule.port_min}-${rule.port_max} ${rule.cidr}`,
            )
            .join("; "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "servers",
        header: ({ column }) => (
          <DataGridColumnHeader title="Servers" column={column} visibility />
        ),
        cell: ({ row }) => row.original.servers.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Network"
        description="IP groups, subnets, VPCs, security groups, and DNS resources."
      />

      <ResourceTable
        title="IP Groups"
        description="Named IP groups with gateway, netmask, nameservers, node scope, and address ranges."
        columns={poolColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["network", "pools"]}
        query={(request) => fetchPage<IpPoolView>("/api/v1/ip-pools", request)}
        searchPlaceholder="Search IP groups…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "cidr", label: "CIDR", type: "text" },
          { key: "gateway", label: "Gateway", type: "text" },
          { key: "netmask", label: "Netmask", type: "text" },
          { key: "dns_servers", label: "Nameservers", type: "text" },
          { key: "nodes", label: "Nodes", type: "text" },
          { key: "address_count", label: "Addresses", type: "text" },
        ]}
        rowActions={(pool) => [
          {
            label: selectedPool === pool.id ? "Selected" : "Select",
            icon: Check,
            disabled: selectedPool === pool.id,
            onSelect: () => setSelectedPool(pool.id),
          },
        ]}
        actions={[
          {
            label: "Add IP group",
            icon: Plus,
            onClick: () => setCreatingPool(true),
          },
        ]}
      />

      {selectedPool !== "" ? (
        <ResourceTable
          key={selectedPool}
          title="Pool addresses"
          description="Addresses in the selected IP group."
          columns={addressColumns}
          getRowId={(row) => row.id}
          getRowLabel={(row) => row.address}
          queryKey={["network", "pool-addresses", selectedPool]}
          query={loadPoolAddresses}
          searchPlaceholder="Search addresses…"
          filters={[
            { key: "address", label: "Address", type: "text" },
            { key: "state", label: "State", type: "text" },
            { key: "primary", label: "Primary", type: "text" },
            { key: "server_id", label: "Server", type: "text" },
            { key: "ptr", label: "PTR", type: "text" },
          ]}
          rowActions={(address) => [
            {
              label: "Set PTR",
              icon: Pencil,
              onSelect: () => {
                setPtrAddress(address.address)
                setCreatingPtr(true)
              },
            },
          ]}
          actions={[
            {
              label: "Add address",
              icon: Plus,
              variant: "outline",
              onClick: () => setCreatingAddress(true),
            },
            {
              label: "Add range",
              icon: Plus,
              variant: "outline",
              onClick: () => setCreatingRange(true),
            },
            {
              label: "Allocate IP",
              icon: Network,
              variant: "outline",
              onClick: () => setCreatingAllocate(true),
            },
          ]}
        />
      ) : null}

      <ResourceTable
        title="IPv6 subnets"
        columns={subnetColumns}
        getRowId={(row) => row.id}
        queryKey={["network", "ipv6"]}
        query={(request) =>
          fetchPage<Ipv6SubnetView>("/api/v1/ipv6-subnets", request)
        }
        searchPlaceholder="Search IPv6 subnets…"
        showRowActions={false}
      />

      <ResourceTable
        title="VPCs"
        columns={vpcColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["network", "vpcs"]}
        query={(request) => fetchPage<VpcView>("/api/v1/vpcs", request)}
        searchPlaceholder="Search VPCs…"
        rowActions={(vpc) => {
          const actions: RowAction[] = [
            {
              label: "Add subnet",
              icon: Plus,
              onSelect: () => {
                setSubnetVpc(vpc.id)
                setCreatingSubnet(true)
              },
            },
            {
              label: "Attach server",
              icon: Link2,
              onSelect: () => {
                setAttachVpcId(vpc.id)
                setCreatingAttach(true)
              },
            },
            {
              label: "Enable NAT",
              icon: Globe,
              onSelect: () => {
                setNatVpcId(vpc.id)
                setCreatingNat(true)
              },
            },
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeVpc.isPending,
              onSelect: () => setDeletingVpc(vpc),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add VPC",
            icon: Plus,
            onClick: () => setCreatingVpc(true),
          },
          {
            label: "Request peering",
            icon: Link2,
            variant: "outline",
            onClick: () => setCreatingPeering(true),
          },
        ]}
      />

      <ResourceTable
        title="Security groups"
        columns={groupColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["network", "groups"]}
        query={(request) =>
          fetchPage<SecurityGroupView>("/api/v1/security-groups", request)
        }
        searchPlaceholder="Search security groups…"
        rowActions={(group) => {
          const actions: RowAction[] = [
            {
              label: "Add rule",
              icon: Plus,
              onSelect: () => {
                setRuleGroup(group.id)
                setCreatingRule(true)
              },
            },
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeGroup.isPending,
              onSelect: () => setDeletingGroup(group),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add group",
            icon: Plus,
            onClick: () => setCreatingGroup(true),
          },
        ]}
      />

      {canDns ? <AdminDnsSections /> : null}

      <FormSheet
        open={creatingPool}
        onOpenChange={setCreatingPool}
        title="Add IP group"
        description="Create an IPv4 pool or IPv6 subnet."
        submitLabel={
          poolFamily === "ipv6" ? "Create IPv6 group" : "Create IP group"
        }
        pending={createPool.isPending}
        error={createPool.error}
        onSubmit={() => createPool.mutate()}
      >
        <Field
          id="pool-name"
          label="Name"
          value={poolName}
          onChange={setPoolName}
          required={poolFamily === "ipv4"}
        />
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="pool-family"
            value={poolFamily}
            onChange={setPoolFamily}
          >
            <SelectOption value="ipv4">IPv4</SelectOption>
            <SelectOption value="ipv6">IPv6</SelectOption>
          </SelectInput>
        </div>
        <Field
          id="pool-cidr"
          label="Network (CIDR)"
          value={poolCidr}
          onChange={setPoolCidr}
          required
        />
        <Field
          id="pool-gateway"
          label="Gateway"
          value={poolGateway}
          onChange={setPoolGateway}
          required
        />
        {poolFamily === "ipv4" ? (
          <>
            <Field
              id="pool-dns-1"
              label="Nameserver 1"
              value={poolDns1}
              onChange={setPoolDns1}
            />
            <Field
              id="pool-dns-2"
              label="Nameserver 2"
              value={poolDns2}
              onChange={setPoolDns2}
            />
            <Field
              id="pool-nodes"
              label="Node IDs (comma-separated)"
              value={poolNodes}
              onChange={setPoolNodes}
            />
            <Field
              id="pool-server-groups"
              label="Server group IDs (comma-separated)"
              value={poolServerGroups}
              onChange={setPoolServerGroups}
            />
            <div className="flex flex-col gap-1.5">
              <SelectInput
                id="pool-entry-mode"
                value={poolEntryMode}
                onChange={setPoolEntryMode}
              >
                <SelectOption value="range">IP range</SelectOption>
                <SelectOption value="manual">Manual IP</SelectOption>
              </SelectInput>
            </div>
            {poolEntryMode === "range" ? (
              <>
                <Field
                  id="pool-first-ip"
                  label="First IP"
                  value={poolFirstIp}
                  onChange={setPoolFirstIp}
                />
                <Field
                  id="pool-last-ip"
                  label="Last IP"
                  value={poolLastIp}
                  onChange={setPoolLastIp}
                />
              </>
            ) : (
              <Field
                id="pool-manual-ip"
                label="IP address"
                value={poolManualIp}
                onChange={setPoolManualIp}
              />
            )}
          </>
        ) : (
          <p className="text-sm text-muted-foreground">
            IPv6 groups allocate addresses automatically.
          </p>
        )}
      </FormSheet>

      <FormSheet
        open={creatingAddress}
        onOpenChange={setCreatingAddress}
        title="Add address"
        submitLabel="Add address"
        pending={addAddress.isPending}
        error={addAddress.error}
        onSubmit={() => addAddress.mutate()}
      >
        <Field
          id="pool-address"
          label="Address"
          value={addressValue}
          onChange={setAddressValue}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingRange}
        onOpenChange={setCreatingRange}
        title="Add address range"
        submitLabel="Add range"
        pending={addRange.isPending}
        error={addRange.error}
        onSubmit={() => addRange.mutate()}
      >
        <Field
          id="pool-range-first"
          label="First IP"
          value={rangeFirst}
          onChange={setRangeFirst}
          required
        />
        <Field
          id="pool-range-last"
          label="Last IP"
          value={rangeLast}
          onChange={setRangeLast}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingAllocate}
        onOpenChange={setCreatingAllocate}
        title="Allocate IP"
        submitLabel="Allocate"
        pending={allocate.isPending}
        error={allocate.error}
        onSubmit={() => allocate.mutate()}
      >
        <Field
          id="pool-allocate-server"
          label="Server id"
          value={allocateServer}
          onChange={setAllocateServer}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingPtr}
        onOpenChange={setCreatingPtr}
        title="Set PTR"
        submitLabel="Set PTR"
        pending={setPtr.isPending}
        error={setPtr.error}
        onSubmit={() => setPtr.mutate()}
      >
        <Field
          id="pool-ptr-address"
          label="PTR address"
          value={ptrAddress}
          onChange={setPtrAddress}
          required
        />
        <Field
          id="pool-ptr-name"
          label="PTR name"
          value={ptrName}
          onChange={setPtrName}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingVpc}
        onOpenChange={setCreatingVpc}
        title="Add VPC"
        submitLabel="Create VPC"
        pending={createVpcAction.isPending}
        error={createVpcAction.error}
        onSubmit={() => createVpcAction.mutate()}
      >
        <Field
          id="vpc-name"
          label="Name"
          value={vpcName}
          onChange={setVpcName}
          required
        />
        <Field
          id="vpc-group"
          label="Server group id"
          value={vpcGroup}
          onChange={setVpcGroup}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingSubnet}
        onOpenChange={setCreatingSubnet}
        title="Add subnet"
        submitLabel="Add subnet"
        pending={addVpcSubnetAction.isPending}
        error={addVpcSubnetAction.error}
        onSubmit={() => addVpcSubnetAction.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="vpc-subnet-vpc"
            value={subnetVpc}
            onChange={setSubnetVpc}
          >
            <SelectOption value="">Pick a VPC</SelectOption>
            {(vpcLookup.data ?? []).map((vpc) => (
              <SelectOption key={vpc.id} value={vpc.id}>
                {vpc.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="vpc-subnet-cidr"
          label="CIDR"
          value={vpcSubnetCidr}
          onChange={setVpcSubnetCidr}
          required
        />
        <Field
          id="vpc-subnet-gateway"
          label="Gateway"
          value={vpcSubnetGateway}
          onChange={setVpcSubnetGateway}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingAttach}
        onOpenChange={setCreatingAttach}
        title="Attach server"
        submitLabel="Attach server"
        pending={attachServerAction.isPending}
        error={attachServerAction.error}
        onSubmit={() => attachServerAction.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="attach-vpc"
            value={attachVpcId}
            onChange={setAttachVpcId}
          >
            <SelectOption value="">Pick a VPC</SelectOption>
            {(vpcLookup.data ?? []).map((vpc) => (
              <SelectOption key={vpc.id} value={vpc.id}>
                {vpc.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="attach-vpc-server"
          label="Server id"
          value={attachServer}
          onChange={setAttachServer}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingNat}
        onOpenChange={setCreatingNat}
        title="Enable NAT"
        submitLabel="Enable NAT"
        pending={createNatAction.isPending}
        error={createNatAction.error}
        onSubmit={() => createNatAction.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput id="nat-vpc" value={natVpcId} onChange={setNatVpcId}>
            <SelectOption value="">Pick a VPC</SelectOption>
            {(vpcLookup.data ?? []).map((vpc) => (
              <SelectOption key={vpc.id} value={vpc.id}>
                {vpc.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="nat-subnet"
          label="Subnet id"
          value={natSubnet}
          onChange={setNatSubnet}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingPeering}
        onOpenChange={setCreatingPeering}
        title="Request peering"
        submitLabel="Request peering"
        pending={requestPeering.isPending}
        error={requestPeering.error}
        onSubmit={() => requestPeering.mutate()}
      >
        <Field
          id="peer-requester"
          label="Requester VPC"
          value={peerRequester}
          onChange={setPeerRequester}
          required
        />
        <Field
          id="peer-target"
          label="Target VPC"
          value={peerTarget}
          onChange={setPeerTarget}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingGroup}
        onOpenChange={setCreatingGroup}
        title="Add security group"
        submitLabel="Create group"
        pending={createGroup.isPending}
        error={createGroup.error}
        onSubmit={() => createGroup.mutate()}
      >
        <Field
          id="security-group-name"
          label="Name"
          value={groupName}
          onChange={setGroupName}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingRule}
        onOpenChange={setCreatingRule}
        title="Add rule"
        submitLabel="Add rule"
        pending={addRule.isPending}
        error={addRule.error}
        onSubmit={() => addRule.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="rule-group"
            value={ruleGroup}
            onChange={setRuleGroup}
          >
            <SelectOption value="">Pick a group</SelectOption>
            {(groupLookup.data ?? []).map((group) => (
              <SelectOption key={group.id} value={group.id}>
                {group.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="rule-cidr"
          label="CIDR"
          value={ruleCidr}
          onChange={setRuleCidr}
          required
        />
        <Field
          id="rule-protocol"
          label="Protocol"
          value={ruleProtocol}
          onChange={setRuleProtocol}
          required
        />
        <Field
          id="rule-port-min"
          label="Port min"
          type="number"
          value={ruleMin}
          onChange={setRuleMin}
          required
        />
        <Field
          id="rule-port-max"
          label="Port max"
          type="number"
          value={ruleMax}
          onChange={setRuleMax}
          required
        />
      </FormSheet>

      <AlertDialog
        open={deletingVpc !== null}
        onOpenChange={(open) => !open && setDeletingVpc(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete VPC</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingVpc?.name}? Its subnets and attached servers lose
              the VPC network.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeVpc.isPending}
              onClick={() => {
                if (deletingVpc) removeVpc.mutate(deletingVpc.id)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingGroup !== null}
        onOpenChange={(open) => !open && setDeletingGroup(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete security group</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingGroup?.name}? Servers using it lose its rules.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeGroup.isPending}
              onClick={() => {
                if (deletingGroup) removeGroup.mutate(deletingGroup.id)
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
