import type { ColumnDef } from "@tanstack/react-table"
import type { ServerView } from "@/client"
import {
  getServerFirewall,
  removeServerFirewall,
  setServerFirewallRules,
} from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Button } from "@/components/ui/button"
import {
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { filterItems } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

type FirewallRuleRow = {
  id: string
  action: string
  source: string
  destination: string
  ports: string
  protocol: string
}

const ruleColumns: ColumnDef<DataGridFeatures, FirewallRuleRow>[] = [
  { id: "action", header: "Action", cell: ({ row }) => row.original.action },
  { id: "source", header: "Source", cell: ({ row }) => row.original.source },
  {
    id: "destination",
    header: "Destination",
    cell: ({ row }) => row.original.destination,
  },
  { id: "ports", header: "Ports", cell: ({ row }) => row.original.ports },
  {
    id: "protocol",
    header: "Protocol",
    cell: ({ row }) => row.original.protocol,
  },
]

/// The server firewall and its rules.
export function FirewallPanel({ server }: { server: ServerView }) {
  const firewall = useList(["server", server.id, "firewall"], async () => {
    const { data } = await getServerFirewall({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ? [data] : []
  })
  const [source, setSource] = useText("0.0.0.0/0")
  const [destination, setDestination] = useText("0.0.0.0/0")
  const [ports, setPorts] = useText("22")
  const [protocol, setProtocol] = useText("tcp")
  const [ruleAction, setRuleAction] = useText("allow")
  const saveRules = useAction(async () => {
    const current = firewall.data?.[0]?.rules ?? []
    await setServerFirewallRules({
      path: { id: server.id },
      body: {
        rules: [
          ...current,
          { action: ruleAction, source, destination, ports, protocol },
        ],
      },
      throwOnError: true,
    })
  }, [["server", server.id, "firewall"]])
  const clear = useAction(async () => {
    await removeServerFirewall({
      path: { id: server.id },
      throwOnError: true,
    })
  }, [["server", server.id, "firewall"]])

  const rules: FirewallRuleRow[] = (firewall.data?.[0]?.rules ?? []).map(
    (rule, index) => ({ ...rule, id: `${rule.action}-${index}` }),
  )

  return (
    <div className="flex flex-col gap-4">
      <Section
        title="Firewall"
        error={firewall.error ?? saveRules.error ?? clear.error}
      >
        <FormRow
          submit="Add rule"
          pending={saveRules.isPending}
          onSubmit={() => saveRules.mutate(undefined)}
        >
          <Field
            id="firewall-rule-action"
            label="Action"
            value={ruleAction}
            onChange={setRuleAction}
            required
          />
          <Field
            id="firewall-rule-source"
            label="Source"
            value={source}
            onChange={setSource}
            required
          />
          <Field
            id="firewall-rule-destination"
            label="Destination"
            value={destination}
            onChange={setDestination}
            required
          />
          <Field
            id="firewall-rule-ports"
            label="Ports"
            value={ports}
            onChange={setPorts}
            required
          />
          <Field
            id="firewall-rule-protocol"
            label="Protocol"
            value={protocol}
            onChange={setProtocol}
            required
          />
        </FormRow>
        <Button
          variant="destructive"
          size="sm"
          disabled={clear.isPending}
          onClick={() => clear.mutate(undefined)}
        >
          Clear firewall
        </Button>
      </Section>
      <ResourceTable
        title="Rules"
        description="Rules applied to this server."
        columns={ruleColumns}
        getRowId={(row) => row.id}
        queryKey={["server", server.id, "firewall", "table", rules.length]}
        query={async (request) => {
          const filtered = filterItems(rules, request.filter)
          const term = request.search?.trim().toLowerCase() ?? ""
          const matching =
            term === ""
              ? filtered
              : filtered.filter((rule) =>
                  `${rule.action} ${rule.source} ${rule.destination} ${rule.ports} ${rule.protocol}`
                    .toLowerCase()
                    .includes(term),
                )
          const start = (request.page - 1) * request.perPage

          return {
            data: matching.slice(start, start + request.perPage),
            meta: {
              page: request.page,
              per_page: request.perPage,
              total: matching.length,
            },
          }
        }}
        showRowActions={false}
      />
    </div>
  )
}
