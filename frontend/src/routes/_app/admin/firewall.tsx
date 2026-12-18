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
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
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

export const Route = createFileRoute("/_app/admin/firewall")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["firewall list"])
  },
  component: FirewallScreen,
})

function FirewallScreen() {
  const { t } = useTranslation()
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
      <AdminPageHeader
        title={t("admin.firewall.title")}
        description={t("admin.firewall.description")}
      />

      <Section
        title={t("admin.firewall.plans")}
        error={plans.error ?? createPlan.error ?? removePlan.error}
      >
        <FormRow
          submit={t("admin.firewall.createPlan")}
          pending={createPlan.isPending}
          onSubmit={() => createPlan.mutate(undefined)}
        >
          <Field
            id="firewall-plan-name"
            label={t("common.name")}
            value={planName}
            onChange={setPlanName}
            required
          />
          <Field
            id="firewall-plan-scope"
            label={t("common.scope")}
            value={planScope}
            onChange={setPlanScope}
            required
          />
        </FormRow>
        <DataTable
          rows={plans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.scope"), render: (row) => row.scope },
            {
              header: t("admin.firewall.rules"),
              render: (row) =>
                row.rules
                  .map(
                    (rule) =>
                      `${rule.action} ${rule.protocol} ${rule.source} -> ${rule.destination} ${rule.ports}`,
                  )
                  .join("; ") || t("common.none"),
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
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.firewall.applyPlan")}
        error={applyPlan.error ?? bulkApply.error ?? setRules.error}
      >
        <FormRow
          submit={t("admin.firewall.applyToServer")}
          pending={applyPlan.isPending}
          onSubmit={() => applyPlan.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="apply-plan"
              value={applyPlanId}
              onChange={setApplyPlanId}
            >
              <SelectOption value="">
                {t("admin.firewall.pickPlan")}
              </SelectOption>
              {(plans.data ?? []).map((plan) => (
                <SelectOption key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="apply-server"
            label={t("admin.firewall.serverId")}
            value={applyServer}
            onChange={setApplyServer}
            required
          />
        </FormRow>
        <FormRow
          submit={t("admin.firewall.bulkApply")}
          pending={bulkApply.isPending}
          onSubmit={() => bulkApply.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="bulk-plan"
              value={bulkPlanId}
              onChange={setBulkPlanId}
            >
              <SelectOption value="">
                {t("admin.firewall.pickPlan")}
              </SelectOption>
              {(plans.data ?? []).map((plan) => (
                <SelectOption key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="bulk-servers"
            label={t("admin.firewall.serverIds")}
            value={bulkServers}
            onChange={setBulkServers}
            required
          />
        </FormRow>
        <FormRow
          submit={t("admin.firewall.replaceRules")}
          pending={setRules.isPending}
          onSubmit={() => setRules.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput id="rule-plan" value={rulePlan} onChange={setRulePlan}>
              <SelectOption value="">
                {t("admin.firewall.pickPlan")}
              </SelectOption>
              {(plans.data ?? []).map((plan) => (
                <SelectOption key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="rule-source"
            label={t("common.source")}
            value={ruleSource}
            onChange={setRuleSource}
            required
          />
          <Field
            id="rule-destination"
            label={t("common.destination")}
            value={ruleDestination}
            onChange={setRuleDestination}
            required
          />
          <Field
            id="rule-ports"
            label={t("common.ports")}
            value={rulePorts}
            onChange={setRulePorts}
            required
          />
          <Field
            id="rule-protocol"
            label={t("common.protocol")}
            value={ruleProtocol}
            onChange={setRuleProtocol}
            required
          />
        </FormRow>
      </Section>
    </div>
  )
}
