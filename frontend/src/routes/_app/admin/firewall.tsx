import { useQuery } from "@tanstack/react-query"
import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import {
  applyFirewallPlan,
  bulkApplyFirewallPlan,
  createFirewallPlan,
  deleteFirewallPlan,
  type FirewallPlanView,
  setFirewallPlanRules,
} from "@/client"
import { AdminPageHeader, ErrorAlert } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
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
import { Button } from "@/components/ui/button"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
} from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"

export const Route = createFileRoute("/_app/admin/firewall")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["firewall list"])
  },
  component: FirewallScreen,
})

type PlanDraft = {
  name: string
  scope: string
}

const emptyPlanDraft: PlanDraft = { name: "", scope: "admin" }

type ApplyDraft = {
  planId: string
  serverId: string
}

type BulkDraft = {
  planId: string
  servers: string
}

type RulesDraft = {
  planId: string
  source: string
  destination: string
  ports: string
  protocol: string
}

const emptyRulesDraft: RulesDraft = {
  planId: "",
  source: "0.0.0.0/0",
  destination: "0.0.0.0/0",
  ports: "22",
  protocol: "tcp",
}

function FirewallScreen() {
  const invalidate = [["firewall", "plans"]]

  const removePlan = useAction(
    (id: string) => deleteFirewallPlan({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [creating, setCreating] = useState(false)
  const [planDraft, setPlanDraft] = useState<PlanDraft>(emptyPlanDraft)
  const [deleting, setDeleting] = useState<FirewallPlanView | null>(null)
  const [applying, setApplying] = useState<FirewallPlanView | null>(null)
  const [applyDraft, setApplyDraft] = useState<ApplyDraft>({
    planId: "",
    serverId: "",
  })
  const [bulkApplying, setBulkApplying] = useState<FirewallPlanView | null>(
    null,
  )
  const [bulkDraft, setBulkDraft] = useState<BulkDraft>({
    planId: "",
    servers: "",
  })
  const [editingRules, setEditingRules] = useState<FirewallPlanView | null>(
    null,
  )
  const [rulesDraft, setRulesDraft] = useState<RulesDraft>(emptyRulesDraft)

  const applyPlan = useAction(async () => {
    await applyFirewallPlan({
      path: { id: applyDraft.planId },
      body: { server_id: applyDraft.serverId },
      throwOnError: true,
    })
  }, invalidate)
  const bulkApply = useAction(async () => {
    await bulkApplyFirewallPlan({
      path: { id: bulkDraft.planId },
      body: {
        servers: bulkDraft.servers
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
      },
      throwOnError: true,
    })
  }, invalidate)
  const setRules = useAction(async () => {
    await setFirewallPlanRules({
      path: { id: rulesDraft.planId },
      body: {
        rules: [
          {
            action: "allow",
            source: rulesDraft.source,
            destination: rulesDraft.destination,
            ports: rulesDraft.ports,
            protocol: rulesDraft.protocol,
          },
        ],
      },
      throwOnError: true,
    })
  }, invalidate)
  const createPlan = useAction(async () => {
    await createFirewallPlan({
      body: { name: planDraft.name, scope: planDraft.scope, rules: [] },
      throwOnError: true,
    })
  }, invalidate)

  const planOptions = useQuery({
    queryKey: ["firewall", "plans", "options"],
    queryFn: () =>
      fetchPage<FirewallPlanView>("/api/v1/firewall/plans", {
        page: 1,
        perPage: 100,
      }),
    enabled:
      applying !== null || bulkApplying !== null || editingRules !== null,
  })
  const plans = planOptions.data?.data ?? []

  const columns = useMemo<ColumnDef<DataGridFeatures, FirewallPlanView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "scope",
        header: ({ column }) => (
          <DataGridColumnHeader title="Scope" column={column} visibility />
        ),
        cell: ({ row }) => row.original.scope,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "rules",
        header: ({ column }) => (
          <DataGridColumnHeader title="Rules" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.rules
            .map(
              (rule) =>
                `${rule.action} ${rule.protocol} ${rule.source} -> ${rule.destination} ${rule.ports}`,
            )
            .join("; ") || "none",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.name}
            actions={[
              {
                label: "Apply to server",
                onSelect: () => {
                  setApplyDraft({ planId: row.original.id, serverId: "" })
                  setApplying(row.original)
                },
              },
              {
                label: "Bulk apply",
                onSelect: () => {
                  setBulkDraft({ planId: row.original.id, servers: "" })
                  setBulkApplying(row.original)
                },
              },
              {
                label: "Replace rules",
                onSelect: () => {
                  setRulesDraft({ ...emptyRulesDraft, planId: row.original.id })
                  setEditingRules(row.original)
                },
              },
              {
                label: "Delete",
                destructive: true,
                onSelect: () => setDeleting(row.original),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [],
  )

  const failure =
    createPlan.error ??
    removePlan.error ??
    applyPlan.error ??
    bulkApply.error ??
    setRules.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Firewall"
        description="Firewall rules and policies."
      />
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Firewall plans"
        columns={columns}
        getRowId={(plan) => plan.id}
        queryKey={["firewall", "plans"]}
        query={(request) =>
          fetchPage<FirewallPlanView>("/api/v1/firewall/plans", request)
        }
        searchPlaceholder="Search plans…"
        actions={
          <Button
            onClick={() => {
              setPlanDraft(emptyPlanDraft)
              setCreating(true)
            }}
          >
            Add plan
          </Button>
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create plan"
        description="Define a firewall plan."
        submitLabel="Create plan"
        pending={createPlan.isPending}
        error={createPlan.error}
        onSubmit={() =>
          createPlan.mutate(undefined, {
            onSuccess: () => {
              setCreating(false)
              setPlanDraft(emptyPlanDraft)
            },
          })
        }
      >
        <Field
          id="firewall-plan-name"
          label="Name"
          value={planDraft.name}
          onChange={(name) => setPlanDraft({ ...planDraft, name })}
          required
        />
        <Field
          id="firewall-plan-scope"
          label="Scope"
          value={planDraft.scope}
          onChange={(scope) => setPlanDraft({ ...planDraft, scope })}
          required
        />
      </FormSheet>

      <FormSheet
        open={applying !== null}
        onOpenChange={(open) => {
          if (!open) {
            setApplying(null)
          }
        }}
        title="Apply plan"
        description={
          applying ? `Apply ${applying.name} to one server.` : undefined
        }
        submitLabel="Apply to server"
        pending={applyPlan.isPending}
        error={applyPlan.error}
        onSubmit={() =>
          applyPlan.mutate(undefined, {
            onSuccess: () => setApplying(null),
          })
        }
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="apply-plan"
            value={applyDraft.planId}
            onChange={(planId) => setApplyDraft({ ...applyDraft, planId })}
          >
            <SelectOption value="">Pick a plan</SelectOption>
            {plans.map((plan) => (
              <SelectOption key={plan.id} value={plan.id}>
                {plan.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="apply-server"
          label="Server id"
          value={applyDraft.serverId}
          onChange={(serverId) => setApplyDraft({ ...applyDraft, serverId })}
          required
        />
      </FormSheet>

      <FormSheet
        open={bulkApplying !== null}
        onOpenChange={(open) => {
          if (!open) {
            setBulkApplying(null)
          }
        }}
        title="Bulk apply plan"
        description={
          bulkApplying
            ? `Apply ${bulkApplying.name} to several servers.`
            : undefined
        }
        submitLabel="Bulk apply"
        pending={bulkApply.isPending}
        error={bulkApply.error}
        onSubmit={() =>
          bulkApply.mutate(undefined, {
            onSuccess: () => setBulkApplying(null),
          })
        }
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="bulk-plan"
            value={bulkDraft.planId}
            onChange={(planId) => setBulkDraft({ ...bulkDraft, planId })}
          >
            <SelectOption value="">Pick a plan</SelectOption>
            {plans.map((plan) => (
              <SelectOption key={plan.id} value={plan.id}>
                {plan.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="bulk-servers"
          label="Server ids (comma separated)"
          value={bulkDraft.servers}
          onChange={(servers) => setBulkDraft({ ...bulkDraft, servers })}
          required
        />
      </FormSheet>

      <FormSheet
        open={editingRules !== null}
        onOpenChange={(open) => {
          if (!open) {
            setEditingRules(null)
          }
        }}
        title="Replace rules"
        description={
          editingRules
            ? `Replace every rule on ${editingRules.name}.`
            : undefined
        }
        submitLabel="Replace rules"
        pending={setRules.isPending}
        error={setRules.error}
        onSubmit={() =>
          setRules.mutate(undefined, {
            onSuccess: () => setEditingRules(null),
          })
        }
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="rule-plan"
            value={rulesDraft.planId}
            onChange={(planId) => setRulesDraft({ ...rulesDraft, planId })}
          >
            <SelectOption value="">Pick a plan</SelectOption>
            {plans.map((plan) => (
              <SelectOption key={plan.id} value={plan.id}>
                {plan.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="rule-source"
          label="Source"
          value={rulesDraft.source}
          onChange={(source) => setRulesDraft({ ...rulesDraft, source })}
          required
        />
        <Field
          id="rule-destination"
          label="Destination"
          value={rulesDraft.destination}
          onChange={(destination) =>
            setRulesDraft({ ...rulesDraft, destination })
          }
          required
        />
        <Field
          id="rule-ports"
          label="Ports"
          value={rulesDraft.ports}
          onChange={(ports) => setRulesDraft({ ...rulesDraft, ports })}
          required
        />
        <Field
          id="rule-protocol"
          label="Protocol"
          value={rulesDraft.protocol}
          onChange={(protocol) => setRulesDraft({ ...rulesDraft, protocol })}
          required
        />
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete plan</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Servers using it keep their current
              rules.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removePlan.isPending}
              onClick={() => {
                if (deleting) {
                  removePlan.mutate(deleting.id, {
                    onSuccess: () => setDeleting(null),
                  })
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
