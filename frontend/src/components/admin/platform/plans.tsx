import {
  createUserPlan,
  createVpsPlan,
  deleteVpsPlan,
  listUserPlans,
  listVpsPlans,
} from "@/client"
import { Badge } from "@/components/ui/badge"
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

/// VPS and user plans.
export function PlansSettings() {
  const vpsPlans = useList(["platform", "vps-plans"], async () => {
    const { data } = await listVpsPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const userPlans = useList(["platform", "user-plans"], async () => {
    const { data } = await listUserPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [
    ["platform", "vps-plans"],
    ["platform", "user-plans"],
  ]
  const removeVpsPlan = useAction(
    (id: string) => deleteVpsPlan({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [vpsPlanName, setVpsPlanName] = useText()
  const [vpsPlanCores, setVpsPlanCores] = useText("1")
  const [vpsPlanMemory, setVpsPlanMemory] = useText("1024")
  const [vpsPlanDisk, setVpsPlanDisk] = useText("10")
  const [vpsPlanBandwidth, setVpsPlanBandwidth] = useText("1000")
  const [vpsPlanReinstall, setVpsPlanReinstall] = useText("0")
  const createVpsPlanAction = useAction(async () => {
    await createVpsPlan({
      body: {
        name: vpsPlanName,
        reinstall_limit: Number(vpsPlanReinstall),
        resources: {
          cores: Number(vpsPlanCores),
          memory_mb: Number(vpsPlanMemory),
          disk_gb: Number(vpsPlanDisk),
          bandwidth_gb: Number(vpsPlanBandwidth),
        },
      },
      throwOnError: true,
    })
  }, invalidate)

  const [userPlanName, setUserPlanName] = useText()
  const createUserPlanAction = useAction(async () => {
    await createUserPlan({
      body: { name: userPlanName, caps: {} },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <Section
        title="VPS plans"
        error={
          vpsPlans.error ?? createVpsPlanAction.error ?? removeVpsPlan.error
        }
      >
        <FormRow
          submit="Create plan"
          pending={createVpsPlanAction.isPending}
          onSubmit={() => createVpsPlanAction.mutate(undefined)}
        >
          <Field
            id="vps-plan-name"
            label="Name"
            value={vpsPlanName}
            onChange={setVpsPlanName}
            required
          />
          <Field
            id="vps-plan-cores"
            label="Cores"
            type="number"
            value={vpsPlanCores}
            onChange={setVpsPlanCores}
            required
          />
          <Field
            id="vps-plan-memory"
            label="Memory MB"
            type="number"
            value={vpsPlanMemory}
            onChange={setVpsPlanMemory}
            required
          />
          <Field
            id="vps-plan-disk"
            label="Disk GB"
            type="number"
            value={vpsPlanDisk}
            onChange={setVpsPlanDisk}
            required
          />
          <Field
            id="vps-plan-bandwidth"
            label="Bandwidth GB"
            type="number"
            value={vpsPlanBandwidth}
            onChange={setVpsPlanBandwidth}
            required
          />
          <Field
            id="vps-plan-reinstall"
            label="Reinstall limit"
            type="number"
            value={vpsPlanReinstall}
            onChange={setVpsPlanReinstall}
            required
          />
        </FormRow>
        <DataTable
          rows={vpsPlans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Cores", render: (row) => row.resources.cores },
            { header: "Memory", render: (row) => row.resources.memory_mb },
            { header: "Disk", render: (row) => row.resources.disk_gb },
            {
              header: "Enabled",
              render: (row) => (
                <Badge variant={row.enabled ? "default" : "outline"}>
                  {row.enabled ? "yes" : "no"}
                </Badge>
              ),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeVpsPlan.isPending}
                  onClick={() => removeVpsPlan.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="User plans"
        error={userPlans.error ?? createUserPlanAction.error}
      >
        <FormRow
          submit="Create user plan"
          pending={createUserPlanAction.isPending}
          onSubmit={() => createUserPlanAction.mutate(undefined)}
        >
          <Field
            id="user-plan-name"
            label="Name"
            value={userPlanName}
            onChange={setUserPlanName}
            required
          />
        </FormRow>
        <DataTable
          rows={userPlans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Max servers",
              render: (row) => row.caps.max_servers ?? "unlimited",
            },
          ]}
        />
      </Section>
    </div>
  )
}
