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
import { useTranslation } from "@/lib/i18n"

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
  const { t } = useTranslation()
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

      return data?.data ?? []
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
        title={t("admin.network.title")}
        description={t("admin.network.description")}
      />

      <Section
        title={t("admin.network.ipPools")}
        error={pools.error ?? createPool.error}
      >
        <FormRow
          submit={t("admin.network.createPool")}
          pending={createPool.isPending}
          onSubmit={() => createPool.mutate(undefined)}
        >
          <Field
            id="pool-name"
            label={t("common.name")}
            value={poolName}
            onChange={setPoolName}
            required
          />
          <Field
            id="pool-cidr"
            label={t("common.cidr")}
            value={poolCidr}
            onChange={setPoolCidr}
            required
          />
          <Field
            id="pool-gateway"
            label={t("common.gateway")}
            value={poolGateway}
            onChange={setPoolGateway}
            required
          />
        </FormRow>
        <DataTable
          rows={pools.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.cidr"), render: (row) => row.cidr },
            { header: t("common.gateway"), render: (row) => row.gateway },
            {
              header: t("admin.network.netmask"),
              render: (row) => row.netmask,
            },
            {
              header: t("admin.network.addresses"),
              render: (row) => row.address_count,
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant={selectedPool === row.id ? "default" : "outline"}
                  size="sm"
                  onClick={() => setSelectedPool(row.id)}
                >
                  {selectedPool === row.id
                    ? t("admin.network.selected")
                    : t("admin.network.select")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      {selectedPool !== "" ? (
        <Section
          title={t("admin.network.poolAddresses")}
          error={
            addresses.error ??
            addAddress.error ??
            allocate.error ??
            setPtr.error
          }
        >
          <FormRow
            submit={t("admin.network.addAddress")}
            pending={addAddress.isPending}
            onSubmit={() => addAddress.mutate(undefined)}
          >
            <Field
              id="pool-address"
              label={t("common.address")}
              value={addressValue}
              onChange={setAddressValue}
              required
            />
          </FormRow>
          <FormRow
            submit={t("admin.network.allocate")}
            pending={allocate.isPending}
            onSubmit={() => allocate.mutate(undefined)}
          >
            <Field
              id="pool-allocate-server"
              label={t("admin.network.serverId")}
              value={allocateServer}
              onChange={setAllocateServer}
              required
            />
          </FormRow>
          <FormRow
            submit={t("admin.network.setPtr")}
            pending={setPtr.isPending}
            onSubmit={() => setPtr.mutate(undefined)}
          >
            <Field
              id="pool-ptr-address"
              label={t("admin.network.ptrAddress")}
              value={ptrAddress}
              onChange={setPtrAddress}
              required
            />
            <Field
              id="pool-ptr-name"
              label={t("admin.network.ptrName")}
              value={ptrName}
              onChange={setPtrName}
              required
            />
          </FormRow>
          <DataTable
            rows={addresses.data ?? []}
            rowKey={(row) => row.id}
            columns={[
              { header: t("common.address"), render: (row) => row.address },
              {
                header: t("common.state"),
                render: (row) => (
                  <Badge variant={row.state === "free" ? "outline" : "default"}>
                    {row.state}
                  </Badge>
                ),
              },
              {
                header: t("admin.network.primary"),
                render: (row) => (row.primary ? t("common.yes") : ""),
              },
              {
                header: t("admin.network.server"),
                render: (row) => row.server_id ?? "",
              },
              { header: "PTR", render: (row) => row.ptr ?? "" },
            ]}
          />
        </Section>
      ) : null}

      <Section
        title={t("admin.network.ipv6Subnets")}
        error={subnets.error ?? createSubnet.error}
      >
        <FormRow
          submit={t("admin.network.addIpv6")}
          pending={createSubnet.isPending}
          onSubmit={() => createSubnet.mutate(undefined)}
        >
          <Field
            id="subnet-cidr"
            label={t("common.cidr")}
            value={subnetCidr}
            onChange={setSubnetCidr}
            required
          />
          <Field
            id="subnet-gateway"
            label={t("common.gateway")}
            value={subnetGateway}
            onChange={setSubnetGateway}
            required
          />
        </FormRow>
        <DataTable
          rows={subnets.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.cidr"), render: (row) => row.cidr },
            { header: t("common.gateway"), render: (row) => row.gateway },
            {
              header: t("admin.network.allocated"),
              render: (row) => row.allocated,
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.network.vpcs")}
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
          submit={t("admin.network.createVpc")}
          pending={createVpcAction.isPending}
          onSubmit={() => createVpcAction.mutate(undefined)}
        >
          <Field
            id="vpc-name"
            label={t("common.name")}
            value={vpcName}
            onChange={setVpcName}
            required
          />
          <Field
            id="vpc-group"
            label={t("admin.network.serverGroupId")}
            value={vpcGroup}
            onChange={setVpcGroup}
            required
          />
        </FormRow>
        <DataTable
          rows={vpcs.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.owner"), render: (row) => row.owner_id },
            {
              header: t("admin.network.group"),
              render: (row) => row.server_group_id,
            },
            {
              header: t("admin.network.subnets"),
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
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />

        <FormRow
          submit={t("admin.network.addSubnet")}
          pending={addVpcSubnetAction.isPending}
          onSubmit={() => addVpcSubnetAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="vpc-subnet-vpc"
              value={subnetVpc}
              onChange={setSubnetVpc}
            >
              <SelectOption value="">{t("admin.network.pickVpc")}</SelectOption>
              {(vpcs.data ?? []).map((vpc) => (
                <SelectOption key={vpc.id} value={vpc.id}>
                  {vpc.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="vpc-subnet-cidr"
            label={t("common.cidr")}
            value={vpcSubnetCidr}
            onChange={setVpcSubnetCidr}
            required
          />
          <Field
            id="vpc-subnet-gateway"
            label={t("common.gateway")}
            value={vpcSubnetGateway}
            onChange={setVpcSubnetGateway}
            required
          />
        </FormRow>

        <FormRow
          submit={t("admin.network.attachServer")}
          pending={attachServerAction.isPending}
          onSubmit={() => attachServerAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="attach-vpc"
              value={attachVpcId}
              onChange={setAttachVpcId}
            >
              <SelectOption value="">{t("admin.network.pickVpc")}</SelectOption>
              {(vpcs.data ?? []).map((vpc) => (
                <SelectOption key={vpc.id} value={vpc.id}>
                  {vpc.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="attach-vpc-server"
            label={t("admin.network.serverId")}
            value={attachServer}
            onChange={setAttachServer}
            required
          />
        </FormRow>

        <FormRow
          submit={t("admin.network.enableNat")}
          pending={createNatAction.isPending}
          onSubmit={() => createNatAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput id="nat-vpc" value={natVpcId} onChange={setNatVpcId}>
              <SelectOption value="">{t("admin.network.pickVpc")}</SelectOption>
              {(vpcs.data ?? []).map((vpc) => (
                <SelectOption key={vpc.id} value={vpc.id}>
                  {vpc.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="nat-subnet"
            label={t("admin.network.subnetId")}
            value={natSubnet}
            onChange={setNatSubnet}
            required
          />
        </FormRow>

        <FormRow
          submit={t("admin.network.requestPeering")}
          pending={requestPeering.isPending}
          onSubmit={() => requestPeering.mutate(undefined)}
        >
          <Field
            id="peer-requester"
            label={t("admin.network.requesterVpc")}
            value={peerRequester}
            onChange={setPeerRequester}
            required
          />
          <Field
            id="peer-target"
            label={t("admin.network.targetVpc")}
            value={peerTarget}
            onChange={setPeerTarget}
            required
          />
        </FormRow>
      </Section>

      <Section
        title={t("admin.network.securityGroups")}
        error={
          groups.error ??
          createGroup.error ??
          removeGroup.error ??
          addRule.error
        }
      >
        <FormRow
          submit={t("admin.network.createGroup")}
          pending={createGroup.isPending}
          onSubmit={() => createGroup.mutate(undefined)}
        >
          <Field
            id="security-group-name"
            label={t("common.name")}
            value={groupName}
            onChange={setGroupName}
            required
          />
        </FormRow>
        <DataTable
          rows={groups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("admin.network.rules"),
              render: (row) =>
                row.rules
                  .map(
                    (rule) =>
                      `${rule.direction} ${rule.protocol} ${rule.port_min}-${rule.port_max} ${rule.cidr}`,
                  )
                  .join("; "),
            },
            {
              header: t("admin.network.servers"),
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
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />

        <FormRow
          submit={t("admin.network.addRule")}
          pending={addRule.isPending}
          onSubmit={() => addRule.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="rule-group"
              value={ruleGroup}
              onChange={setRuleGroup}
            >
              <SelectOption value="">
                {t("admin.network.pickGroup")}
              </SelectOption>
              {(groups.data ?? []).map((group) => (
                <SelectOption key={group.id} value={group.id}>
                  {group.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="rule-cidr"
            label={t("common.cidr")}
            value={ruleCidr}
            onChange={setRuleCidr}
            required
          />
          <Field
            id="rule-protocol"
            label={t("common.protocol")}
            value={ruleProtocol}
            onChange={setRuleProtocol}
            required
          />
          <Field
            id="rule-port-min"
            label={t("admin.network.portMin")}
            type="number"
            value={ruleMin}
            onChange={setRuleMin}
            required
          />
          <Field
            id="rule-port-max"
            label={t("admin.network.portMax")}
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
