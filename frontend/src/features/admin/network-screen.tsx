//! The administration Network screen: IP groups and IPv6 subnets.

import { useQuery } from "@tanstack/react-query"
import { Pencil, Plus } from "lucide-react"
import { useMemo, useState } from "react"
import type {
  IpPoolView,
  Ipv6SubnetView,
  NodeGroupView,
  NodeView,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { hasPermission } from "@/components/admin/permissions"
import { tableColumns } from "@/features/admin/columns"
import {
  IpGroupSheet,
  Ipv6SubnetSheet,
  type NetworkOption,
} from "@/features/admin/network-sheets"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"

function joinLabels(ids: string[], names: Map<string, string>): string {
  const labels = ids.map((id) => names.get(id) ?? id)
  return labels.length === 0 ? "—" : labels.join(", ")
}
const IPV6_MODE_LABELS: Record<string, string> = {
  address: "Individual addresses",
  router: "Router subnets",
  mixed: "Both",
}

/// IP groups and IPv6 subnets with the same field set, each edited in a side
/// sheet that manages addresses.
export function NetworkScreen() {
  const account = useSession().data
  const canReadNodes = account ? hasPermission(account, "node list") : false
  const canReadGroups = account
    ? hasPermission(account, "clustering list")
    : false
  const nodesQuery = useQuery({
    queryKey: ["network", "node-options"],
    // server-paging: allowed — node options are not paged
    queryFn: () => fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 200 }),
    enabled: canReadNodes,
  })
  const groupsQuery = useQuery({
    queryKey: ["network", "node-group-options"],
    queryFn: () =>
      // server-paging: allowed — node-group options are not paged
      fetchAllPages<NodeGroupView>("/api/v1/node-groups", { perPage: 200 }),
    enabled: canReadGroups,
  })
  const nodeOptions = useMemo<NetworkOption[]>(
    () =>
      (nodesQuery.data ?? []).map((node) => ({
        value: node.id,
        label: node.name,
      })),
    [nodesQuery.data],
  )
  const groupOptions = useMemo<NetworkOption[]>(
    () =>
      (groupsQuery.data ?? []).map((group) => ({
        value: group.id,
        label: group.name,
      })),
    [groupsQuery.data],
  )

  const [poolSheet, setPoolSheet] = useState<{
    open: boolean
    pool: IpPoolView | null
  }>({ open: false, pool: null })
  const [subnetSheet, setSubnetSheet] = useState<{
    open: boolean
    subnet: Ipv6SubnetView | null
  }>({ open: false, subnet: null })

  const poolColumns = useMemo(() => {
    const nodeNames = new Map(
      nodeOptions.map((option) => [option.value, option.label]),
    )
    const groupNames = new Map(
      groupOptions.map((option) => [option.value, option.label]),
    )

    return tableColumns<IpPoolView>([
      {
        accessorKey: "name",
        id: "name",
        title: "Name",
        cell: (row) => <span className="font-medium">{row.name}</span>,
        primary: true,
        sorting: true,
        minSize: 120,
      },
      {
        accessorKey: "cidr",
        id: "cidr",
        title: "CIDR",
        cell: (row) => row.cidr,
      },
      {
        accessorKey: "gateway",
        id: "gateway",
        title: "Gateway",
        cell: (row) => row.gateway,
      },
      {
        accessorKey: "netmask",
        id: "netmask",
        title: "Netmask",
        cell: (row) => row.netmask,
      },
      {
        id: "dns_servers",
        title: "Nameservers",
        cell: (row) => row.dns_servers.join(", ") || "—",
      },
      {
        id: "nodes",
        title: "Nodes",
        cell: (row) => joinLabels(row.nodes, nodeNames),
      },
      {
        id: "node_groups",
        title: "Node groups",
        cell: (row) => joinLabels(row.node_groups, groupNames),
      },
      {
        accessorKey: "address_count",
        id: "address_count",
        title: "Addresses",
        cell: (row) => row.address_count,
      },
    ])
  }, [nodeOptions, groupOptions])

  const subnetColumns = useMemo(() => {
    const nodeNames = new Map(
      nodeOptions.map((option) => [option.value, option.label]),
    )
    const groupNames = new Map(
      groupOptions.map((option) => [option.value, option.label]),
    )

    return tableColumns<Ipv6SubnetView>([
      {
        accessorKey: "name",
        id: "name",
        title: "Name",
        cell: (row) => <span className="font-medium">{row.name}</span>,
        primary: true,
        sorting: true,
        minSize: 120,
      },
      {
        accessorKey: "cidr",
        id: "cidr",
        title: "CIDR",
        cell: (row) => row.cidr,
      },
      {
        accessorKey: "gateway",
        id: "gateway",
        title: "Gateway",
        cell: (row) => row.gateway,
      },
      {
        accessorKey: "netmask",
        id: "netmask",
        title: "Netmask",
        cell: (row) => row.netmask,
      },
      {
        accessorKey: "mode",
        id: "mode",
        title: "Mode",
        cell: (row) => IPV6_MODE_LABELS[row.mode] ?? row.mode,
      },
      {
        id: "dns_servers",
        title: "Nameservers",
        cell: (row) => row.dns_servers.join(", ") || "—",
      },
      {
        id: "nodes",
        title: "Nodes",
        cell: (row) => joinLabels(row.nodes, nodeNames),
      },
      {
        id: "node_groups",
        title: "Node groups",
        cell: (row) => joinLabels(row.node_groups, groupNames),
      },
      {
        accessorKey: "allocated",
        id: "allocated",
        title: "Allocated",
        cell: (row) => row.allocated,
      },
    ])
  }, [nodeOptions, groupOptions])

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Network"
        description="IP groups and IPv6 subnets."
      />

      <ResourceTable
        title="IP Groups"
        description="IPv4 groups with gateway, netmask, nameservers, node scope, and addresses."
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
          { key: "node_groups", label: "Node groups", type: "text" },
          { key: "address_count", label: "Addresses", type: "text" },
        ]}
        rowActions={(pool) => [
          {
            label: "Edit",
            icon: Pencil,
            onSelect: () => setPoolSheet({ open: true, pool }),
          },
        ]}
        actions={[
          {
            label: "Add IP group",
            icon: Plus,
            onClick: () => setPoolSheet({ open: true, pool: null }),
          },
        ]}
      />

      <ResourceTable
        title="IPv6 subnets"
        description="IPv6 subnets with gateway, netmask, nameservers, node scope, and allocations."
        columns={subnetColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["network", "ipv6"]}
        query={(request) =>
          fetchPage<Ipv6SubnetView>("/api/v1/ipv6-subnets", request)
        }
        searchPlaceholder="Search IPv6 subnets…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "cidr", label: "CIDR", type: "text" },
          { key: "gateway", label: "Gateway", type: "text" },
          { key: "netmask", label: "Netmask", type: "text" },
          { key: "dns_servers", label: "Nameservers", type: "text" },
          { key: "nodes", label: "Nodes", type: "text" },
          { key: "node_groups", label: "Node groups", type: "text" },
          { key: "allocated", label: "Allocated", type: "text" },
          { key: "mode", label: "Mode", type: "text" },
        ]}
        rowActions={(subnet) => [
          {
            label: "Edit",
            icon: Pencil,
            onSelect: () => setSubnetSheet({ open: true, subnet }),
          },
        ]}
        actions={[
          {
            label: "Add IPv6 subnet",
            icon: Plus,
            onClick: () => setSubnetSheet({ open: true, subnet: null }),
          },
        ]}
      />

      <IpGroupSheet
        open={poolSheet.open}
        onOpenChange={(open) =>
          setPoolSheet((current) => ({ ...current, open }))
        }
        pool={poolSheet.pool}
        nodeOptions={nodeOptions}
        groupOptions={groupOptions}
      />
      <Ipv6SubnetSheet
        open={subnetSheet.open}
        onOpenChange={(open) =>
          setSubnetSheet((current) => ({ ...current, open }))
        }
        subnet={subnetSheet.subnet}
        nodeOptions={nodeOptions}
        groupOptions={groupOptions}
      />
    </div>
  )
}
