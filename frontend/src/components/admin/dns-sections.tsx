import { useQuery } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { FlaskConical, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  addDnsRecord,
  createDnsPlan,
  createDnsServer,
  createDnsZone,
  createDomainForwarding,
  type DnsPlanView,
  type DnsServerView,
  type DnsZoneView,
  deleteDnsServer,
  deleteDnsZone,
  deleteDomainForwarding,
  enableReverseDns,
  type ForwardingView,
  removeDnsRecord,
  setDnsPtr,
  testDnsServer,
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
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useText,
} from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

/// DNS servers, plans, zones, records, reverse DNS, and domain forwarding,
/// stacked for the Network screen.
export function AdminDnsSections() {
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

  const zoneLookup = useQuery({
    queryKey: [...["dns", "zones"], "lookup"],
    queryFn: () =>
      fetchPage<DnsZoneView>("/api/v1/dns-zones", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })
  const planLookup = useQuery({
    queryKey: [...["dns", "plans"], "lookup"],
    queryFn: () =>
      fetchPage<DnsPlanView>("/api/v1/dns-plans", {
        page: 1,
        perPage: 100,
      }).then((page) => page.data),
  })
  const removeForwarding = useAction(
    (id: string) =>
      deleteDomainForwarding({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [creatingServer, setCreatingServer] = useState(false)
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
    setCreatingServer(false)
  }, invalidate)

  const [creatingPlan, setCreatingPlan] = useState(false)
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
    setCreatingPlan(false)
  }, invalidate)

  const [creatingZone, setCreatingZone] = useState(false)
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
    setCreatingZone(false)
  }, invalidate)

  const [creatingForwarding, setCreatingForwarding] = useState(false)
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
    setCreatingForwarding(false)
  }, invalidate)

  const [deletingServer, setDeletingServer] = useState<DnsServerView | null>(
    null,
  )
  const [deletingZone, setDeletingZone] = useState<DnsZoneView | null>(null)
  const [deletingForwarding, setDeletingForwarding] =
    useState<ForwardingView | null>(null)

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

  const serverColumns = useMemo<ColumnDef<DataGridFeatures, DnsServerView>[]>(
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
        accessorKey: "port",
        id: "port",
        header: ({ column }) => (
          <DataGridColumnHeader title="Port" column={column} visibility />
        ),
        cell: ({ row }) => row.original.port,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "role",
        id: "role",
        header: ({ column }) => (
          <DataGridColumnHeader title="Role" column={column} visibility />
        ),
        cell: ({ row }) => row.original.role,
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
    ],
    [],
  )

  const planColumns = useMemo<ColumnDef<DataGridFeatures, DnsPlanView>[]>(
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
        accessorKey: "default_ttl",
        id: "ttl",
        header: ({ column }) => (
          <DataGridColumnHeader title="TTL" column={column} visibility />
        ),
        cell: ({ row }) => row.original.default_ttl,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "max_zones",
        id: "zones",
        header: ({ column }) => (
          <DataGridColumnHeader title="Max zones" column={column} visibility />
        ),
        cell: ({ row }) => row.original.max_zones,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "max_records_per_domain",
        id: "records",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Max records"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.max_records_per_domain,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const zoneColumns = useMemo<ColumnDef<DataGridFeatures, DnsZoneView>[]>(
    () => [
      {
        accessorKey: "domain",
        id: "domain",
        header: ({ column }) => (
          <DataGridColumnHeader title="Domain" column={column} visibility />
        ),
        cell: ({ row }) => row.original.domain,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "ttl",
        id: "ttl",
        header: ({ column }) => (
          <DataGridColumnHeader title="TTL" column={column} visibility />
        ),
        cell: ({ row }) => row.original.ttl,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.reverse ? "reverse" : "forward"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "records",
        header: ({ column }) => (
          <DataGridColumnHeader title="Records" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="flex flex-col gap-1">
            {row.original.records.map((record) => (
              <span key={record.id} className="flex items-center gap-2">
                {record.type} {record.name} {record.value}
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={removeRecord.isPending}
                  onClick={() =>
                    removeRecord.mutate({
                      id: row.original.id,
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
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [removeRecord.isPending, removeRecord.mutate],
  )

  const forwardingColumns = useMemo<
    ColumnDef<DataGridFeatures, ForwardingView>[]
  >(
    () => [
      {
        accessorKey: "domain",
        id: "domain",
        header: ({ column }) => (
          <DataGridColumnHeader title="Domain" column={column} visibility />
        ),
        cell: ({ row }) => row.original.domain,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "target_url",
        id: "target",
        header: ({ column }) => (
          <DataGridColumnHeader title="Target" column={column} visibility />
        ),
        cell: ({ row }) => row.original.target_url,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "protocol",
        header: ({ column }) => (
          <DataGridColumnHeader title="Protocol" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant="outline">{row.original.protocol}</Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <>
      <ResourceTable
        title="DNS servers"
        columns={serverColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["dns", "servers"]}
        query={(request) =>
          fetchPage<DnsServerView>("/api/v1/dns-servers", request)
        }
        searchPlaceholder="Search DNS servers…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "address", label: "Address", type: "text" },
          { key: "port", label: "Port", type: "text" },
          { key: "role", label: "Role", type: "text" },
          { key: "has_credentials", label: "Credentials", type: "text" },
        ]}
        rowActions={(server) => {
          const actions: RowAction[] = [
            {
              label: "Test",
              icon: FlaskConical,
              disabled: testServer.isPending,
              onSelect: () => testServer.mutate(server.id),
            },
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingServer(server),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add server",
            icon: Plus,
            onClick: () => setCreatingServer(true),
          },
        ]}
      />

      <ResourceTable
        title="DNS plans"
        columns={planColumns}
        getRowId={(row) => row.id}
        queryKey={["dns", "plans"]}
        query={(request) =>
          fetchPage<DnsPlanView>("/api/v1/dns-plans", request)
        }
        searchPlaceholder="Search DNS plans…"
        showRowActions={false}
        actions={[
          {
            label: "Add plan",
            icon: Plus,
            onClick: () => setCreatingPlan(true),
          },
        ]}
      />

      <ResourceTable
        title="Zones"
        columns={zoneColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.domain}
        queryKey={["dns", "zones"]}
        query={(request) =>
          fetchPage<DnsZoneView>("/api/v1/dns-zones", request)
        }
        searchPlaceholder="Search zones…"
        filters={[
          { key: "domain", label: "Domain", type: "text" },
          { key: "ttl", label: "TTL", type: "text" },
          { key: "reverse", label: "Kind", type: "text" },
          { key: "records", label: "Records", type: "text" },
        ]}
        rowActions={(zone) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingZone(zone),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add zone",
            icon: Plus,
            onClick: () => setCreatingZone(true),
          },
        ]}
      />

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
              {(zoneLookup.data ?? []).map((zone) => (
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

      <ResourceTable
        title="Domain forwarding"
        columns={forwardingColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.domain}
        queryKey={["dns", "forwardings"]}
        query={(request) =>
          fetchPage<ForwardingView>("/api/v1/domain-forwardings", request)
        }
        searchPlaceholder="Search forwardings…"
        rowActions={(forwarding) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingForwarding(forwarding),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add forwarding",
            icon: Plus,
            onClick: () => setCreatingForwarding(true),
          },
        ]}
      />

      <FormSheet
        open={creatingServer}
        onOpenChange={setCreatingServer}
        title="Add DNS server"
        submitLabel="Add"
        pending={createServerAction.isPending}
        error={createServerAction.error}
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
      </FormSheet>

      <FormSheet
        open={creatingPlan}
        onOpenChange={setCreatingPlan}
        title="Add DNS plan"
        submitLabel="Add"
        pending={createPlanAction.isPending}
        error={createPlanAction.error}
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
      </FormSheet>

      <FormSheet
        open={creatingZone}
        onOpenChange={setCreatingZone}
        title="Add zone"
        submitLabel="Add"
        pending={createZoneAction.isPending}
        error={createZoneAction.error}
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
          <Label htmlFor="zone-plan">Plan</Label>
          <SelectInput id="zone-plan" value={zonePlan} onChange={setZonePlan}>
            <SelectOption value="">No plan</SelectOption>
            {(planLookup.data ?? []).map((plan) => (
              <SelectOption key={plan.id} value={plan.id}>
                {plan.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
      </FormSheet>

      <FormSheet
        open={creatingForwarding}
        onOpenChange={setCreatingForwarding}
        title="Add forwarding"
        submitLabel="Add"
        pending={createForwardingAction.isPending}
        error={createForwardingAction.error}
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
      </FormSheet>

      <AlertDialog
        open={deletingServer !== null}
        onOpenChange={(open) => !open && setDeletingServer(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete DNS server</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingServer?.name}? Zones served by it stop resolving.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeServer.isPending}
              onClick={() => {
                if (deletingServer) removeServer.mutate(deletingServer.id)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingZone !== null}
        onOpenChange={(open) => !open && setDeletingZone(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete zone</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingZone?.domain} and its records?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeZone.isPending}
              onClick={() => {
                if (deletingZone) removeZone.mutate(deletingZone.id)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingForwarding !== null}
        onOpenChange={(open) => !open && setDeletingForwarding(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete forwarding</AlertDialogTitle>
            <AlertDialogDescription>
              Delete the forwarding for {deletingForwarding?.domain}?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeForwarding.isPending}
              onClick={() => {
                if (deletingForwarding) {
                  removeForwarding.mutate(deletingForwarding.id)
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
