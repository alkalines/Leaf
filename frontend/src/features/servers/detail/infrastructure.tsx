import type { ServerView } from "@/client"
import {
  getServerFirewall,
  removeServerFirewall,
  setServerFirewallRules,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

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

  return (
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
      <DataTable
        rows={firewall.data?.[0]?.rules ?? []}
        rowKey={(row, index) => `${row.action}-${index}`}
        columns={[
          { header: "Action", render: (row) => row.action },
          { header: "Source", render: (row) => row.source },
          { header: "Destination", render: (row) => row.destination },
          { header: "Ports", render: (row) => row.ports },
          { header: "Protocol", render: (row) => row.protocol },
        ]}
      />
      <Button
        variant="destructive"
        size="sm"
        disabled={clear.isPending}
        onClick={() => clear.mutate(undefined)}
      >
        Clear firewall
      </Button>
    </Section>
  )
}
