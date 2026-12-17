import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  applyFirewallPlan,
  bulkApplyFirewallPlan,
  createFirewallPlan,
  deleteFirewallPlan,
  listFirewallPlans,
  setFirewallPlanRules,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Select, SelectItem } from "@/components/ui/select"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { requireAdminResource } from "@/features/sessions/guard"

export const Route = createFileRoute("/_app/admin/firewall")({
  beforeLoad: async ({ context }) => {
    await requireAdminResource(context.queryClient, "firewall")
  },
  component: FirewallScreen,
})

function FirewallScreen() {
  const plans = useList(["firewall", "plans"], async () => {
    const { data } = await listFirewallPlans({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [["firewall", "plans"]]

  const removePlan = useAction(
    (id: string) => deleteFirewallPlan({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [applyPlanId, setApplyPlanId] = useState("")
  const [applyServer, setApplyServer] = useText()
  const [bulkPlanId, setBulkPlanId] = useState("")
  const [bulkServers, setBulkServers] = useText()
  const [rulePlan, setRulePlan] = useState("")
  const [ruleSource, setRuleSource] = useText("0.0.0.0/0")
  const [ruleDestination, setRuleDestination] = useText("0.0.0.0/0")
  const [rulePorts, setRulePorts] = useText("22")
  const [ruleProtocol, setRuleProtocol] = useText("tcp")
  const [planName, setPlanName] = useText()
  const [planScope, setPlanScope] = useText("admin")

  const applyPlan = useAction(async () => {
    await applyFirewallPlan({
      path: { id: applyPlanId },
      body: { server_id: applyServer },
      throwOnError: true,
    })
  }, invalidate)
  const bulkApply = useAction(async () => {
    await bulkApplyFirewallPlan({
      path: { id: bulkPlanId },
      body: {
        servers: bulkServers
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
      },
      throwOnError: true,
    })
  }, invalidate)
  const setRules = useAction(async () => {
    await setFirewallPlanRules({
      path: { id: rulePlan },
      body: {
        rules: [
          {
            action: "allow",
            source: ruleSource,
            destination: ruleDestination,
            ports: rulePorts,
            protocol: ruleProtocol,
          },
        ],
      },
      throwOnError: true,
    })
  }, invalidate)
  const createPlan = useAction(async () => {
    await createFirewallPlan({
      body: { name: planName, scope: planScope, rules: [] },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">Firewall</h1>

      <Section
        title="Firewall plans"
        error={plans.error ?? createPlan.error ?? removePlan.error}
      >
        <FormRow
          submit="Create plan"
          pending={createPlan.isPending}
          onSubmit={() => createPlan.mutate(undefined)}
        >
          <Field
            id="firewall-plan-name"
            label="Name"
            value={planName}
            onChange={setPlanName}
            required
          />
          <Field
            id="firewall-plan-scope"
            label="Scope"
            value={planScope}
            onChange={setPlanScope}
            required
          />
        </FormRow>
        <DataTable
          rows={plans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Scope", render: (row) => row.scope },
            {
              header: "Rules",
              render: (row) =>
                row.rules
                  .map(
                    (rule) =>
                      `${rule.action} ${rule.protocol} ${rule.source} -> ${rule.destination} ${rule.ports}`,
                  )
                  .join("; ") || "none",
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removePlan.isPending}
                  onClick={() => removePlan.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Apply a plan"
        error={applyPlan.error ?? bulkApply.error ?? setRules.error}
      >
        <FormRow
          submit="Apply to server"
          pending={applyPlan.isPending}
          onSubmit={() => applyPlan.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="apply-plan"
              value={applyPlanId}
              onChange={(event) => setApplyPlanId(event.target.value)}
            >
              <SelectItem value="">Pick a plan</SelectItem>
              {(plans.data ?? []).map((plan) => (
                <SelectItem key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectItem>
              ))}
            </Select>
          </div>
          <Field
            id="apply-server"
            label="Server id"
            value={applyServer}
            onChange={setApplyServer}
            required
          />
        </FormRow>
        <FormRow
          submit="Bulk apply"
          pending={bulkApply.isPending}
          onSubmit={() => bulkApply.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="bulk-plan"
              value={bulkPlanId}
              onChange={(event) => setBulkPlanId(event.target.value)}
            >
              <SelectItem value="">Pick a plan</SelectItem>
              {(plans.data ?? []).map((plan) => (
                <SelectItem key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectItem>
              ))}
            </Select>
          </div>
          <Field
            id="bulk-servers"
            label="Server ids (comma separated)"
            value={bulkServers}
            onChange={setBulkServers}
            required
          />
        </FormRow>
        <FormRow
          submit="Replace rules"
          pending={setRules.isPending}
          onSubmit={() => setRules.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="rule-plan"
              value={rulePlan}
              onChange={(event) => setRulePlan(event.target.value)}
            >
              <SelectItem value="">Pick a plan</SelectItem>
              {(plans.data ?? []).map((plan) => (
                <SelectItem key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectItem>
              ))}
            </Select>
          </div>
          <Field
            id="rule-source"
            label="Source"
            value={ruleSource}
            onChange={setRuleSource}
            required
          />
          <Field
            id="rule-destination"
            label="Destination"
            value={ruleDestination}
            onChange={setRuleDestination}
            required
          />
          <Field
            id="rule-ports"
            label="Ports"
            value={rulePorts}
            onChange={setRulePorts}
            required
          />
          <Field
            id="rule-protocol"
            label="Protocol"
            value={ruleProtocol}
            onChange={setRuleProtocol}
            required
          />
        </FormRow>
      </Section>
    </div>
  )
}
