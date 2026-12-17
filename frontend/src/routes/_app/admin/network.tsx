import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  addPoolAddress,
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
  listIpPools,
  listIpv6Subnets,
  listPoolAddresses,
  listSecurityGroups,
  listVpcs,
  requestVpcPeering,
  setPoolPtr,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { Badge } from "@/components/ui/badge"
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

export const Route = createFileRoute("/_app/admin/network")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "network list",
      "ip-pool list",
    ])
  },
  component: NetworkScreen,
})

function NetworkScreen() {
  const pools = useList(["network", "pools"], async () => {
    const { data } = await listIpPools({ throwOnError: true })

    return data?.data ?? []
  })
  const subnets = useList(["network", "ipv6"], async () => {
    const { data } = await listIpv6Subnets({ throwOnError: true })

    return data?.data ?? []
  })
  const vpcs = useList(["network", "vpcs"], async () => {
    const { data } = await listVpcs({ throwOnError: true })

    return data?.data ?? []
  })
  const groups = useList(["network", "groups"], async () => {
    const { data } = await listSecurityGroups({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [
    ["network", "pools"],
    ["network", "ipv6"],
    ["network", "vpcs"],
    ["network", "groups"],
  ]

  const [selectedPool, setSelectedPool] = useState("")
  const addresses = useList(
    ["network", "pool-addresses", selectedPool],
    async () => {
      if (selectedPool === "") {
        return []
      }
      const { data } = await listPoolAddresses({
        path: { id: selectedPool },
        throwOnError: true,
      })

      return data ?? []
    },
  )

  const [poolName, setPoolName] = useText()
  const [poolCidr, setPoolCidr] = useText()
  const [poolGateway, setPoolGateway] = useText()
  const createPool = useAction(async () => {
    await createIpPool({
      body: { name: poolName, cidr: poolCidr, gateway: poolGateway },
      throwOnError: true,
    })
  }, invalidate)

  const [addressValue, setAddressValue] = useText()
  const addAddress = useAction(async () => {
    await addPoolAddress({
      path: { id: selectedPool },
      body: { address: addressValue },
      throwOnError: true,
    })
  }, [...invalidate, ["network", "pool-addresses", selectedPool]])

  const [allocateServer, setAllocateServer] = useText()
  const allocate = useAction(async () => {
    await allocateIp({
      path: { id: selectedPool },
      body: { server_id: allocateServer },
      throwOnError: true,
    })
  }, [...invalidate, ["network", "pool-addresses", selectedPool]])

  const [ptrAddress, setPtrAddress] = useText()
  const [ptrName, setPtrName] = useText()
  const setPtr = useAction(async () => {
    await setPoolPtr({
      path: { id: selectedPool },
      body: { address: ptrAddress, ptr: ptrName },
      throwOnError: true,
    })
  }, [...invalidate, ["network", "pool-addresses", selectedPool]])

  const [subnetCidr, setSubnetCidr] = useText()
  const [subnetGateway, setSubnetGateway] = useText()
  const createSubnet = useAction(async () => {
    await createIpv6Subnet({
      body: { cidr: subnetCidr, gateway: subnetGateway },
      throwOnError: true,
    })
  }, invalidate)

  const [vpcName, setVpcName] = useText()
  const [vpcGroup, setVpcGroup] = useText()
  const createVpcAction = useAction(async () => {
    await createVpc({
      body: { name: vpcName, server_group_id: vpcGroup },
      throwOnError: true,
    })
  }, invalidate)
  const removeVpc = useAction(
    (id: string) => deleteVpc({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [subnetVpc, setSubnetVpc] = useState("")
  const [vpcSubnetCidr, setVpcSubnetCidr] = useText()
  const [vpcSubnetGateway, setVpcSubnetGateway] = useText()
  const addVpcSubnetAction = useAction(async () => {
    await addVpcSubnet({
      path: { id: subnetVpc },
      body: { cidr: vpcSubnetCidr, gateway: vpcSubnetGateway },
      throwOnError: true,
    })
  }, invalidate)

  const [attachVpcId, setAttachVpcId] = useState("")
  const [attachServer, setAttachServer] = useText()
  const attachServerAction = useAction(async () => {
    await attachVpcServer({
      path: { id: attachVpcId },
      body: { server_id: attachServer },
      throwOnError: true,
    })
  }, invalidate)

  const [natVpcId, setNatVpcId] = useState("")
  const [natSubnet, setNatSubnet] = useText()
  const createNatAction = useAction(async () => {
    await createVpcNat({
      path: { id: natVpcId },
      body: { subnet_id: natSubnet },
      throwOnError: true,
    })
  }, invalidate)

  const [peerRequester, setPeerRequester] = useText()
  const [peerTarget, setPeerTarget] = useText()
  const requestPeering = useAction(async () => {
    await requestVpcPeering({
      body: { requester: peerRequester, target: peerTarget },
      throwOnError: true,
    })
  }, invalidate)

  const [groupName, setGroupName] = useText()
  const createGroup = useAction(async () => {
    await createSecurityGroup({
      body: { name: groupName },
      throwOnError: true,
    })
  }, invalidate)
  const removeGroup = useAction(
    (id: string) => deleteSecurityGroup({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [ruleGroup, setRuleGroup] = useState("")
  const [ruleCidr, setRuleCidr] = useText("0.0.0.0/0")
  const [ruleProtocol, setRuleProtocol] = useText("tcp")
  const [ruleMin, setRuleMin] = useText("22")
  const [ruleMax, setRuleMax] = useText("22")
  const addRule = useAction(async () => {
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
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Network"
        description="IP pools, subnets, VPCs, and network resources."
      />

      <Section title="IP pools" error={pools.error ?? createPool.error}>
        <FormRow
          submit="Create pool"
          pending={createPool.isPending}
          onSubmit={() => createPool.mutate(undefined)}
        >
          <Field
            id="pool-name"
            label="Name"
            value={poolName}
            onChange={setPoolName}
            required
          />
          <Field
            id="pool-cidr"
            label="CIDR"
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
        </FormRow>
        <DataTable
          rows={pools.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "CIDR", render: (row) => row.cidr },
            { header: "Gateway", render: (row) => row.gateway },
            { header: "Netmask", render: (row) => row.netmask },
            { header: "Addresses", render: (row) => row.address_count },
            {
              header: "",
              render: (row) => (
                <Button
                  variant={selectedPool === row.id ? "default" : "outline"}
                  size="sm"
                  onClick={() => setSelectedPool(row.id)}
                >
                  {selectedPool === row.id ? "Selected" : "Select"}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      {selectedPool !== "" ? (
        <Section
          title="Pool addresses"
          error={
            addresses.error ??
            addAddress.error ??
            allocate.error ??
            setPtr.error
          }
        >
          <FormRow
            submit="Add address"
            pending={addAddress.isPending}
            onSubmit={() => addAddress.mutate(undefined)}
          >
            <Field
              id="pool-address"
              label="Address"
              value={addressValue}
              onChange={setAddressValue}
              required
            />
          </FormRow>
          <FormRow
            submit="Allocate"
            pending={allocate.isPending}
            onSubmit={() => allocate.mutate(undefined)}
          >
            <Field
              id="pool-allocate-server"
              label="Server id"
              value={allocateServer}
              onChange={setAllocateServer}
              required
            />
          </FormRow>
          <FormRow
            submit="Set PTR"
            pending={setPtr.isPending}
            onSubmit={() => setPtr.mutate(undefined)}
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
          </FormRow>
          <DataTable
            rows={addresses.data ?? []}
            rowKey={(row) => row.id}
            columns={[
              { header: "Address", render: (row) => row.address },
              {
                header: "State",
                render: (row) => (
                  <Badge variant={row.state === "free" ? "outline" : "default"}>
                    {row.state}
                  </Badge>
                ),
              },
              {
                header: "Primary",
                render: (row) => (row.primary ? "yes" : ""),
              },
              { header: "Server", render: (row) => row.server_id ?? "" },
              { header: "PTR", render: (row) => row.ptr ?? "" },
            ]}
          />
        </Section>
      ) : null}

      <Section title="IPv6 subnets" error={subnets.error ?? createSubnet.error}>
        <FormRow
          submit="Add IPv6 subnet"
          pending={createSubnet.isPending}
          onSubmit={() => createSubnet.mutate(undefined)}
        >
          <Field
            id="subnet-cidr"
            label="CIDR"
            value={subnetCidr}
            onChange={setSubnetCidr}
            required
          />
          <Field
            id="subnet-gateway"
            label="Gateway"
            value={subnetGateway}
            onChange={setSubnetGateway}
            required
          />
        </FormRow>
        <DataTable
          rows={subnets.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "CIDR", render: (row) => row.cidr },
            { header: "Gateway", render: (row) => row.gateway },
            { header: "Allocated", render: (row) => row.allocated },
          ]}
        />
      </Section>

      <Section
        title="VPCs"
        error={
          vpcs.error ??
          createVpcAction.error ??
          removeVpc.error ??
          addVpcSubnetAction.error ??
          attachServerAction.error ??
          createNatAction.error ??
          requestPeering.error
        }
      >
        <FormRow
          submit="Create VPC"
          pending={createVpcAction.isPending}
          onSubmit={() => createVpcAction.mutate(undefined)}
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
        </FormRow>
        <DataTable
          rows={vpcs.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Owner", render: (row) => row.owner_id },
            { header: "Group", render: (row) => row.server_group_id },
            {
              header: "Subnets",
              render: (row) => row.subnets.map((s) => s.cidr).join(", "),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeVpc.isPending}
                  onClick={() => removeVpc.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />

        <FormRow
          submit="Add subnet"
          pending={addVpcSubnetAction.isPending}
          onSubmit={() => addVpcSubnetAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="vpc-subnet-vpc"
              value={subnetVpc}
              onChange={setSubnetVpc}
            >
              <SelectOption value="">Pick a VPC</SelectOption>
              {(vpcs.data ?? []).map((vpc) => (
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
        </FormRow>

        <FormRow
          submit="Attach server"
          pending={attachServerAction.isPending}
          onSubmit={() => attachServerAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="attach-vpc"
              value={attachVpcId}
              onChange={setAttachVpcId}
            >
              <SelectOption value="">Pick a VPC</SelectOption>
              {(vpcs.data ?? []).map((vpc) => (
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
        </FormRow>

        <FormRow
          submit="Enable NAT"
          pending={createNatAction.isPending}
          onSubmit={() => createNatAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput id="nat-vpc" value={natVpcId} onChange={setNatVpcId}>
              <SelectOption value="">Pick a VPC</SelectOption>
              {(vpcs.data ?? []).map((vpc) => (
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
        </FormRow>

        <FormRow
          submit="Request peering"
          pending={requestPeering.isPending}
          onSubmit={() => requestPeering.mutate(undefined)}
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
        </FormRow>
      </Section>

      <Section
        title="Security groups"
        error={
          groups.error ??
          createGroup.error ??
          removeGroup.error ??
          addRule.error
        }
      >
        <FormRow
          submit="Create group"
          pending={createGroup.isPending}
          onSubmit={() => createGroup.mutate(undefined)}
        >
          <Field
            id="security-group-name"
            label="Name"
            value={groupName}
            onChange={setGroupName}
            required
          />
        </FormRow>
        <DataTable
          rows={groups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Rules",
              render: (row) =>
                row.rules
                  .map(
                    (rule) =>
                      `${rule.direction} ${rule.protocol} ${rule.port_min}-${rule.port_max} ${rule.cidr}`,
                  )
                  .join("; "),
            },
            {
              header: "Servers",
              render: (row) => row.servers.join(", "),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeGroup.isPending}
                  onClick={() => removeGroup.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />

        <FormRow
          submit="Add rule"
          pending={addRule.isPending}
          onSubmit={() => addRule.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="rule-group"
              value={ruleGroup}
              onChange={setRuleGroup}
            >
              <SelectOption value="">Pick a group</SelectOption>
              {(groups.data ?? []).map((group) => (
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
        </FormRow>
      </Section>
    </div>
  )
}
