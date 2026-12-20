//! Side sheets for creating and editing IP groups and IPv6 subnets.

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Trash2 } from "lucide-react"
import { useEffect, useState } from "react"
import {
  addPoolAddress,
  addPoolAddressRange,
  allocateIpv6RouterPrefix,
  createIpPool,
  createIpv6Subnet,
  type IpPoolView,
  type Ipv6SubnetView,
  type PoolIpView,
  removePoolAddress,
  type ServerView,
  updateIpPool,
  updateIpv6Subnet,
} from "@/client"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import { Badge, StatusBadge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import {
  expandIpv4Range,
  netmaskFromCidr,
  parseIpv4,
} from "@/features/admin/network-addresses"
import { fetchAllPages } from "@/features/admin/query"

/// One selectable node or node group in a combobox.
export type NetworkOption = { value: string; label: string }

type SheetProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
  nodeOptions: NetworkOption[]
  groupOptions: NetworkOption[]
}

function dnsList(first: string, second: string): string[] {
  return [first, second]
    .map((server) => server.trim())
    .filter((server) => server !== "")
}

/// Create or edit an IP group and manage its addresses inside the sheet.
export function IpGroupSheet({
  open,
  onOpenChange,
  nodeOptions,
  groupOptions,
  pool,
}: SheetProps & { pool: IpPoolView | null }) {
  const queryClient = useQueryClient()
  const [name, setName] = useState("")
  const [cidr, setCidr] = useState("")
  const [gateway, setGateway] = useState("")
  const [dns1, setDns1] = useState("")
  const [dns2, setDns2] = useState("")
  const [nodes, setNodes] = useState<string[]>([])
  const [nodeGroups, setNodeGroups] = useState<string[]>([])
  const [stagedAddresses, setStagedAddresses] = useState<string[]>([])
  const [rangeFirst, setRangeFirst] = useState("")
  const [rangeLast, setRangeLast] = useState("")
  const [addressInput, setAddressInput] = useState("")
  const [localError, setLocalError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) {
      return
    }
    setName(pool?.name ?? "")
    setCidr(pool?.cidr ?? "")
    setGateway(pool?.gateway ?? "")
    setDns1(pool?.dns_servers[0] ?? "")
    setDns2(pool?.dns_servers[1] ?? "")
    setNodes(pool?.nodes ?? [])
    setNodeGroups(pool?.node_groups ?? [])
    setStagedAddresses([])
    setRangeFirst("")
    setRangeLast("")
    setAddressInput("")
    setLocalError(null)
  }, [open, pool])

  const poolId = pool?.id ?? null
  const addressesQuery = useQuery({
    queryKey: ["network", "pool-addresses", poolId],
    queryFn: () =>
      // server-paging: allowed — pool addresses load into the edit sheet
      fetchAllPages<PoolIpView>(`/api/v1/ip-pools/${poolId}/addresses`, {
        perPage: 200,
      }),
    enabled: open && poolId !== null,
  })

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["network", "pools"] })
    void queryClient.invalidateQueries({
      queryKey: ["network", "pool-addresses", poolId],
    })
  }

  const createPool = useMutation({
    mutationFn: async () => {
      await createIpPool({
        body: {
          name,
          cidr,
          gateway,
          dns_servers: dnsList(dns1, dns2),
          nodes,
          node_groups: nodeGroups,
          addresses: stagedAddresses,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      onOpenChange(false)
    },
  })

  const updatePool = useMutation({
    mutationFn: async () => {
      if (pool === null) {
        return
      }
      await updateIpPool({
        path: { id: pool.id },
        body: {
          name,
          dns_servers: dnsList(dns1, dns2),
          nodes,
          node_groups: nodeGroups,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      onOpenChange(false)
    },
  })

  const addRange = useMutation({
    mutationFn: async (input: { first: string; last: string }) => {
      if (pool === null) {
        return
      }
      await addPoolAddressRange({
        path: { id: pool.id },
        body: input,
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      setRangeFirst("")
      setRangeLast("")
    },
  })

  const addAddress = useMutation({
    mutationFn: async (input: { address: string }) => {
      if (pool === null) {
        return
      }
      await addPoolAddress({
        path: { id: pool.id },
        body: input,
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      setAddressInput("")
    },
  })

  const removeAddress = useMutation({
    mutationFn: async (addressId: string) => {
      if (pool === null) {
        return
      }
      await removePoolAddress({
        path: { id: pool.id, address_id: addressId },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const handleAddRange = () => {
    setLocalError(null)
    const first = rangeFirst.trim()
    const last = rangeLast.trim()
    if (first === "" || last === "") {
      setLocalError("Enter a first and last IP.")
      return
    }
    if (pool !== null) {
      addRange.mutate({ first, last })
      return
    }
    const result = expandIpv4Range(first, last, stagedAddresses)
    if (result.error !== null) {
      setLocalError(result.error)
      return
    }
    if (result.added.length === 0) {
      setLocalError("Those addresses are already staged.")
      return
    }
    setStagedAddresses([...stagedAddresses, ...result.added])
    setRangeFirst("")
    setRangeLast("")
  }

  const handleAddAddress = () => {
    setLocalError(null)
    const address = addressInput.trim()
    if (parseIpv4(address) === null) {
      setLocalError("Enter a valid IPv4 address.")
      return
    }
    if (pool !== null) {
      addAddress.mutate({ address })
      return
    }
    if (stagedAddresses.includes(address)) {
      setLocalError("That address is already staged.")
      return
    }
    setStagedAddresses([...stagedAddresses, address])
    setAddressInput("")
  }

  const liveAddresses = addressesQuery.data ?? []
  const error =
    localError ??
    createPool.error ??
    updatePool.error ??
    addRange.error ??
    addAddress.error ??
    removeAddress.error ??
    addressesQuery.error

  return (
    <FormSheet
      open={open}
      onOpenChange={onOpenChange}
      title={pool === null ? "Add IP group" : "Edit IP group"}
      description="IPv4 group settings and addresses."
      submitLabel={pool === null ? "Create IP group" : "Save"}
      pending={createPool.isPending || updatePool.isPending}
      error={error}
      onSubmit={() => {
        if (pool === null) {
          createPool.mutate()
        } else {
          updatePool.mutate()
        }
      }}
    >
      <Field
        id="pool-name"
        label="Name"
        value={name}
        onChange={setName}
        required
      />
      <Field
        id="pool-cidr"
        label="Network (CIDR)"
        value={cidr}
        onChange={setCidr}
        disabled={pool !== null}
        required
      />
      <Field
        id="pool-gateway"
        label="Gateway"
        value={gateway}
        onChange={setGateway}
        disabled={pool !== null}
        required
      />
      <Field
        id="pool-netmask"
        label="Netmask"
        value={netmaskFromCidr(cidr)}
        onChange={() => {}}
        readOnly
      />
      <Field
        id="pool-dns-1"
        label="Nameserver 1"
        value={dns1}
        onChange={setDns1}
      />
      <Field
        id="pool-dns-2"
        label="Nameserver 2"
        value={dns2}
        onChange={setDns2}
      />
      <MultiValueInput
        id="pool-nodes"
        label="Nodes"
        options={nodeOptions}
        value={nodes}
        onChange={setNodes}
        allowCustom={false}
        placeholder="Add node…"
      />
      <MultiValueInput
        id="pool-node-groups"
        label="Node groups"
        options={groupOptions}
        value={nodeGroups}
        onChange={setNodeGroups}
        allowCustom={false}
        placeholder="Add node group…"
      />

      <div className="flex flex-col gap-2">
        <h3 className="text-sm font-medium">Addresses</h3>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Address</TableHead>
              <TableHead>State</TableHead>
              <TableHead>Server</TableHead>
              <TableHead className="w-10" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {pool === null
              ? stagedAddresses.map((address) => (
                  <TableRow key={address}>
                    <TableCell>{address}</TableCell>
                    <TableCell>
                      <Badge variant="outline">free</Badge>
                    </TableCell>
                    <TableCell>—</TableCell>
                    <TableCell>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-xs"
                        aria-label={`Remove ${address}`}
                        onClick={() =>
                          setStagedAddresses(
                            stagedAddresses.filter((item) => item !== address),
                          )
                        }
                      >
                        <Trash2 />
                      </Button>
                    </TableCell>
                  </TableRow>
                ))
              : liveAddresses.map((address) => (
                  <TableRow key={address.id}>
                    <TableCell>{address.address}</TableCell>
                    <TableCell>
                      <StatusBadge
                        tone={address.state === "free" ? "outline" : "default"}
                      >
                        {address.state}
                      </StatusBadge>
                    </TableCell>
                    <TableCell>{address.server_id ?? "—"}</TableCell>
                    <TableCell>
                      {address.state === "free" ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-xs"
                          aria-label={`Remove ${address.address}`}
                          disabled={removeAddress.isPending}
                          onClick={() => removeAddress.mutate(address.id)}
                        >
                          <Trash2 />
                        </Button>
                      ) : null}
                    </TableCell>
                  </TableRow>
                ))}
          </TableBody>
        </Table>

        <div className="flex items-end gap-2">
          <Field
            id="pool-range-first"
            label="First IP"
            value={rangeFirst}
            onChange={setRangeFirst}
          />
          <Field
            id="pool-range-last"
            label="Last IP"
            value={rangeLast}
            onChange={setRangeLast}
          />
          <Button
            type="button"
            variant="outline"
            onClick={handleAddRange}
            disabled={addRange.isPending}
          >
            Add range
          </Button>
        </div>
        <div className="flex items-end gap-2">
          <Field
            id="pool-address"
            label="IP address"
            value={addressInput}
            onChange={setAddressInput}
          />
          <Button
            type="button"
            variant="outline"
            onClick={handleAddAddress}
            disabled={addAddress.isPending}
          >
            Add IP
          </Button>
        </div>
      </div>
    </FormSheet>
  )
}

function AllocationTable({
  title,
  column,
  rows,
  empty,
}: {
  title: string
  column: string
  rows: string[]
  empty: string
}) {
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{title}</h3>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{column}</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {rows.map((row) => (
            <TableRow key={row}>
              <TableCell>{row}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      {rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">{empty}</p>
      ) : null}
    </div>
  )
}

/// Create or edit an IPv6 subnet with the same fields as an IP group.
export function Ipv6SubnetSheet({
  open,
  onOpenChange,
  nodeOptions,
  groupOptions,
  subnet,
}: SheetProps & { subnet: Ipv6SubnetView | null }) {
  const queryClient = useQueryClient()
  const [name, setName] = useState("")
  const [cidr, setCidr] = useState("")
  const [gateway, setGateway] = useState("")
  const [mode, setMode] = useState("address")
  const [dns1, setDns1] = useState("")
  const [dns2, setDns2] = useState("")
  const [nodes, setNodes] = useState<string[]>([])
  const [nodeGroups, setNodeGroups] = useState<string[]>([])
  const [serverId, setServerId] = useState("")

  useEffect(() => {
    if (!open) {
      return
    }
    setName(subnet?.name ?? "")
    setCidr(subnet?.cidr ?? "")
    setGateway(subnet?.gateway ?? "")
    setMode(subnet?.mode ?? "address")
    setDns1(subnet?.dns_servers[0] ?? "")
    setDns2(subnet?.dns_servers[1] ?? "")
    setNodes(subnet?.nodes ?? [])
    setNodeGroups(subnet?.node_groups ?? [])
    setServerId("")
  }, [open, subnet])

  const routerMode = subnet !== null && (mode === "router" || mode === "mixed")
  const serversQuery = useQuery({
    queryKey: ["network", "server-options"],
    queryFn: () =>
      // server-paging: allowed — server options for the router-prefix grant are not a paged table
      fetchAllPages<ServerView>("/api/v1/servers", { perPage: 200 }),
    enabled: open && routerMode,
  })

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["network", "ipv6"] })
  }

  const createSubnet = useMutation({
    mutationFn: async () => {
      await createIpv6Subnet({
        body: {
          name,
          cidr,
          gateway,
          mode,
          dns_servers: dnsList(dns1, dns2),
          nodes,
          node_groups: nodeGroups,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      onOpenChange(false)
    },
  })

  const updateSubnet = useMutation({
    mutationFn: async () => {
      if (subnet === null) {
        return
      }
      await updateIpv6Subnet({
        path: { id: subnet.id },
        body: {
          name,
          mode,
          dns_servers: dnsList(dns1, dns2),
          nodes,
          node_groups: nodeGroups,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      onOpenChange(false)
    },
  })

  const grantPrefix = useMutation({
    mutationFn: async () => {
      if (subnet === null) {
        return
      }
      await allocateIpv6RouterPrefix({
        path: { id: subnet.id },
        body: { server_id: serverId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      invalidate()
      setServerId("")
    },
  })

  const error = createSubnet.error ?? updateSubnet.error ?? grantPrefix.error
  const allocated = subnet?.addresses ?? []
  const prefixes = subnet?.router_prefixes ?? []

  return (
    <FormSheet
      open={open}
      onOpenChange={onOpenChange}
      title={subnet === null ? "Add IPv6 subnet" : "Edit IPv6 subnet"}
      description="IPv6 subnet settings and allocated addresses."
      submitLabel={subnet === null ? "Create IPv6 subnet" : "Save"}
      pending={createSubnet.isPending || updateSubnet.isPending}
      error={error}
      onSubmit={() => {
        if (subnet === null) {
          createSubnet.mutate()
        } else {
          updateSubnet.mutate()
        }
      }}
    >
      <Field
        id="subnet-name"
        label="Name"
        value={name}
        onChange={setName}
        required
      />
      <Field
        id="subnet-cidr"
        label="Network (CIDR)"
        value={cidr}
        onChange={setCidr}
        disabled={subnet !== null}
        required
      />
      <Field
        id="subnet-gateway"
        label="Gateway"
        value={gateway}
        onChange={setGateway}
        disabled={subnet !== null}
        required
      />
      <Field
        id="subnet-netmask"
        label="Netmask"
        value={netmaskFromCidr(cidr)}
        onChange={() => {}}
        readOnly
      />
      <Field id="subnet-mode" label="Mode">
        {/* component-duplication: allowed — the IPv6 mode select is the subnet's own field */}
        <SelectInput id="subnet-mode" value={mode} onChange={setMode}>
          <SelectOption value="address">Individual addresses</SelectOption>
          <SelectOption value="router">Router subnets</SelectOption>
          <SelectOption value="mixed">Both</SelectOption>
        </SelectInput>
      </Field>
      <Field
        id="subnet-dns-1"
        label="Nameserver 1"
        value={dns1}
        onChange={setDns1}
      />
      <Field
        id="subnet-dns-2"
        label="Nameserver 2"
        value={dns2}
        onChange={setDns2}
      />
      <MultiValueInput
        id="subnet-nodes"
        label="Nodes"
        options={nodeOptions}
        value={nodes}
        onChange={setNodes}
        allowCustom={false}
        placeholder="Add node…"
      />
      <MultiValueInput
        id="subnet-node-groups"
        label="Node groups"
        options={groupOptions}
        value={nodeGroups}
        onChange={setNodeGroups}
        allowCustom={false}
        placeholder="Add node group…"
      />

      {subnet !== null ? (
        <AllocationTable
          title="Allocated addresses"
          column="Address"
          rows={allocated}
          empty="No addresses allocated."
        />
      ) : null}
      {routerMode ? (
        <AllocationTable
          title="Router prefixes"
          column="Prefix"
          rows={prefixes}
          empty="No router prefixes allocated."
        />
      ) : null}
      {routerMode ? (
        <div className="flex items-end gap-2">
          <Field id="subnet-router-server" label="Server" className="flex-1">
            <SelectInput
              id="subnet-router-server"
              value={serverId}
              onChange={setServerId}
            >
              {(serversQuery.data ?? []).map((server) => (
                <SelectOption key={server.id} value={server.id}>
                  {server.name}
                </SelectOption>
              ))}
            </SelectInput>
          </Field>
          <Button
            type="button"
            variant="outline"
            disabled={serverId === "" || grantPrefix.isPending}
            onClick={() => grantPrefix.mutate()}
          >
            Grant prefix
          </Button>
        </div>
      ) : null}
    </FormSheet>
  )
}
