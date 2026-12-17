import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  addDnsRecord,
  createDnsPlan,
  createDnsServer,
  createDnsZone,
  createDomainForwarding,
  deleteDnsServer,
  deleteDnsZone,
  deleteDomainForwarding,
  enableReverseDns,
  listDnsPlans,
  listDnsServers,
  listDnsZones,
  listDomainForwardings,
  removeDnsRecord,
  setDnsPtr,
  testDnsServer,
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

export const Route = createFileRoute("/_app/admin/dns")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["dns list"])
  },
  component: DnsScreen,
})

function DnsScreen() {
  const servers = useList(["dns", "servers"], async () => {
    const { data } = await listDnsServers({ throwOnError: true })

    return data?.data ?? []
  })
  const zones = useList(["dns", "zones"], async () => {
    const { data } = await listDnsZones({ throwOnError: true })

    return data?.data ?? []
  })
  const plans = useList(["dns", "plans"], async () => {
    const { data } = await listDnsPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const forwardings = useList(["dns", "forwardings"], async () => {
    const { data } = await listDomainForwardings({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [
    ["dns", "servers"],
    ["dns", "zones"],
    ["dns", "plans"],
    ["dns", "forwardings"],
  ]

  const removeServer = useAction(
    (id: string) => deleteDnsServer({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const testServer = useAction(
    (id: string) => testDnsServer({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeZone = useAction(
    (id: string) => deleteDnsZone({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeRecord = useAction(
    (input: { id: string; recordId: string }) =>
      removeDnsRecord({
        path: { id: input.id, record_id: input.recordId },
        throwOnError: true,
      }),
    invalidate,
  )
  const removeForwarding = useAction(
    (id: string) =>
      deleteDomainForwarding({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [serverName, setServerName] = useText()
  const [serverAddress, setServerAddress] = useText()
  const [serverPort, setServerPort] = useText("3306")
  const [serverDatabase, setServerDatabase] = useText()
  const [serverUsername, setServerUsername] = useText()
  const [serverPassword, setServerPassword] = useText()
  const createServerAction = useAction(async () => {
    await createDnsServer({
      body: {
        name: serverName,
        address: serverAddress,
        port: Number(serverPort),
        database: serverDatabase,
        username: serverUsername,
        password: serverPassword,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [planName, setPlanName] = useText()
  const [planTtl, setPlanTtl] = useText("300")
  const [planZones, setPlanZones] = useText("10")
  const [planRecords, setPlanRecords] = useText("100")
  const createPlanAction = useAction(async () => {
    await createDnsPlan({
      body: {
        name: planName,
        default_ttl: Number(planTtl),
        max_zones: Number(planZones),
        max_records_per_domain: Number(planRecords),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [zoneDomain, setZoneDomain] = useText()
  const [zonePlan, setZonePlan] = useState("")
  const createZoneAction = useAction(async () => {
    await createDnsZone({
      body: {
        domain: zoneDomain,
        ...(zonePlan === "" ? {} : { plan_id: zonePlan }),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [recordZone, setRecordZone] = useState("")
  const [recordName, setRecordName] = useText()
  const [recordType, setRecordType] = useText("A")
  const [recordValue, setRecordValue] = useText()
  const [recordTtl, setRecordTtl] = useText("300")
  const addRecordAction = useAction(async () => {
    await addDnsRecord({
      path: { id: recordZone },
      body: {
        name: recordName,
        type: recordType,
        value: recordValue,
        ttl: Number(recordTtl),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [ptrAddress, setPtrAddress] = useText()
  const [ptrName, setPtrName] = useText()
  const [ptrPool, setPtrPool] = useText()
  const setPtr = useAction(async () => {
    await setDnsPtr({
      body: { address: ptrAddress, ptr: ptrName, pool_id: ptrPool },
      throwOnError: true,
    })
  }, invalidate)

  const [reversePool, setReversePool] = useState("")
  const [reverseTtl, setReverseTtl] = useText("300")
  const enableReverse = useAction(async () => {
    await enableReverseDns({
      body: { pool_id: reversePool, ttl: Number(reverseTtl) },
      throwOnError: true,
    })
  }, invalidate)

  const [forwardDomain, setForwardDomain] = useText()
  const [forwardServer, setForwardServer] = useText()
  const [forwardTarget, setForwardTarget] = useText()
  const [forwardPort, setForwardPort] = useText("80")
  const [forwardProtocol, setForwardProtocol] = useText("http")
  const createForwardingAction = useAction(async () => {
    await createDomainForwarding({
      body: {
        domain: forwardDomain,
        server_id: forwardServer,
        target: forwardTarget,
        port: Number(forwardPort),
        protocol: forwardProtocol,
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="DNS"
        description="Servers, zones, plans, and domain forwarding."
      />

      <Section
        title="DNS servers"
        error={
          servers.error ??
          createServerAction.error ??
          removeServer.error ??
          testServer.error
        }
      >
        <FormRow
          submit="Add server"
          pending={createServerAction.isPending}
          onSubmit={() => createServerAction.mutate(undefined)}
        >
          <Field
            id="dns-server-name"
            label="Name"
            value={serverName}
            onChange={setServerName}
            required
          />
          <Field
            id="dns-server-address"
            label="Address"
            value={serverAddress}
            onChange={setServerAddress}
            required
          />
          <Field
            id="dns-server-port"
            label="Port"
            type="number"
            value={serverPort}
            onChange={setServerPort}
            required
          />
          <Field
            id="dns-server-database"
            label="Database"
            value={serverDatabase}
            onChange={setServerDatabase}
            required
          />
          <Field
            id="dns-server-username"
            label="Username"
            value={serverUsername}
            onChange={setServerUsername}
            required
          />
          <Field
            id="dns-server-password"
            label="Password"
            type="password"
            value={serverPassword}
            onChange={setServerPassword}
            required
          />
        </FormRow>
        <DataTable
          rows={servers.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Address", render: (row) => row.address },
            { header: "Port", render: (row) => row.port },
            { header: "Role", render: (row) => row.role },
            {
              header: "Credentials",
              render: (row) => (row.has_credentials ? "stored" : "none"),
            },
            {
              header: "",
              render: (row) => (
                <span className="flex gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={testServer.isPending}
                    onClick={() => testServer.mutate(row.id)}
                  >
                    Test
                  </Button>
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={removeServer.isPending}
                    onClick={() => removeServer.mutate(row.id)}
                  >
                    Delete
                  </Button>
                </span>
              ),
            },
          ]}
        />
      </Section>

      <Section title="DNS plans" error={plans.error ?? createPlanAction.error}>
        <FormRow
          submit="Add plan"
          pending={createPlanAction.isPending}
          onSubmit={() => createPlanAction.mutate(undefined)}
        >
          <Field
            id="dns-plan-name"
            label="Name"
            value={planName}
            onChange={setPlanName}
            required
          />
          <Field
            id="dns-plan-ttl"
            label="Default TTL"
            type="number"
            value={planTtl}
            onChange={setPlanTtl}
            required
          />
          <Field
            id="dns-plan-zones"
            label="Max zones"
            type="number"
            value={planZones}
            onChange={setPlanZones}
            required
          />
          <Field
            id="dns-plan-records"
            label="Max records per domain"
            type="number"
            value={planRecords}
            onChange={setPlanRecords}
            required
          />
        </FormRow>
        <DataTable
          rows={plans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "TTL", render: (row) => row.default_ttl },
            { header: "Max zones", render: (row) => row.max_zones },
            {
              header: "Max records",
              render: (row) => row.max_records_per_domain,
            },
          ]}
        />
      </Section>

      <Section
        title="Zones"
        error={
          zones.error ??
          createZoneAction.error ??
          removeZone.error ??
          removeRecord.error
        }
      >
        <FormRow
          submit="Add zone"
          pending={createZoneAction.isPending}
          onSubmit={() => createZoneAction.mutate(undefined)}
        >
          <Field
            id="zone-domain"
            label="Domain"
            value={zoneDomain}
            onChange={setZoneDomain}
            required
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput id="zone-plan" value={zonePlan} onChange={setZonePlan}>
              <SelectOption value="">No plan</SelectOption>
              {(plans.data ?? []).map((plan) => (
                <SelectOption key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
        </FormRow>
        <DataTable
          rows={zones.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Domain", render: (row) => row.domain },
            { header: "TTL", render: (row) => row.ttl },
            {
              header: "Kind",
              render: (row) => (row.reverse ? "reverse" : "forward"),
            },
            {
              header: "Records",
              render: (row) => (
                <span className="flex flex-col gap-1">
                  {row.records.map((record) => (
                    <span key={record.id} className="flex items-center gap-2">
                      {record.type} {record.name} {record.value}
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={removeRecord.isPending}
                        onClick={() =>
                          removeRecord.mutate({
                            id: row.id,
                            recordId: record.id,
                          })
                        }
                      >
                        Remove
                      </Button>
                    </span>
                  ))}
                </span>
              ),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeZone.isPending}
                  onClick={() => removeZone.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section title="Records" error={addRecordAction.error}>
        <FormRow
          submit="Add record"
          pending={addRecordAction.isPending}
          onSubmit={() => addRecordAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="record-zone"
              value={recordZone}
              onChange={setRecordZone}
            >
              <SelectOption value="">Pick a zone</SelectOption>
              {(zones.data ?? []).map((zone) => (
                <SelectOption key={zone.id} value={zone.id}>
                  {zone.domain}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="record-name"
            label="Name"
            value={recordName}
            onChange={setRecordName}
            required
          />
          <Field
            id="record-type"
            label="Type"
            value={recordType}
            onChange={setRecordType}
            required
          />
          <Field
            id="record-value"
            label="Value"
            value={recordValue}
            onChange={setRecordValue}
            required
          />
          <Field
            id="record-ttl"
            label="TTL"
            type="number"
            value={recordTtl}
            onChange={setRecordTtl}
            required
          />
        </FormRow>
      </Section>

      <Section title="Reverse DNS" error={setPtr.error ?? enableReverse.error}>
        <FormRow
          submit="Set PTR"
          pending={setPtr.isPending}
          onSubmit={() => setPtr.mutate(undefined)}
        >
          <Field
            id="dns-ptr-address"
            label="Address"
            value={ptrAddress}
            onChange={setPtrAddress}
            required
          />
          <Field
            id="dns-ptr-pool"
            label="Pool id"
            value={ptrPool}
            onChange={setPtrPool}
            required
          />
          <Field
            id="dns-ptr-name"
            label="PTR name"
            value={ptrName}
            onChange={setPtrName}
            required
          />
        </FormRow>
        <FormRow
          submit="Enable reverse zone"
          pending={enableReverse.isPending}
          onSubmit={() => enableReverse.mutate(undefined)}
        >
          <Field
            id="reverse-pool"
            label="Pool id"
            value={reversePool}
            onChange={setReversePool}
            required
          />
          <Field
            id="reverse-ttl"
            label="TTL"
            type="number"
            value={reverseTtl}
            onChange={setReverseTtl}
            required
          />
        </FormRow>
      </Section>

      <Section
        title="Domain forwarding"
        error={
          forwardings.error ??
          createForwardingAction.error ??
          removeForwarding.error
        }
      >
        <FormRow
          submit="Add forwarding"
          pending={createForwardingAction.isPending}
          onSubmit={() => createForwardingAction.mutate(undefined)}
        >
          <Field
            id="forward-domain"
            label="Domain"
            value={forwardDomain}
            onChange={setForwardDomain}
            required
          />
          <Field
            id="forward-server"
            label="Server id"
            value={forwardServer}
            onChange={setForwardServer}
            required
          />
          <Field
            id="forward-target"
            label="Target"
            value={forwardTarget}
            onChange={setForwardTarget}
            required
          />
          <Field
            id="forward-port"
            label="Port"
            type="number"
            value={forwardPort}
            onChange={setForwardPort}
            required
          />
          <Field
            id="forward-protocol"
            label="Protocol"
            value={forwardProtocol}
            onChange={setForwardProtocol}
            required
          />
        </FormRow>
        <DataTable
          rows={forwardings.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Domain", render: (row) => row.domain },
            { header: "Target", render: (row) => row.target_url },
            {
              header: "Protocol",
              render: (row) => <Badge variant="outline">{row.protocol}</Badge>,
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeForwarding.isPending}
                  onClick={() => removeForwarding.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
