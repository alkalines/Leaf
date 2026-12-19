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
import { useTranslation } from "@/lib/i18n"

/// VPS and user plans.
export function PlansSettings() {
  const { t } = useTranslation()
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
        title={t("admin.platform.plansVps")}
        error={
          vpsPlans.error ?? createVpsPlanAction.error ?? removeVpsPlan.error
        }
      >
        <FormRow
          submit={t("admin.platform.createPlan")}
          pending={createVpsPlanAction.isPending}
          onSubmit={() => createVpsPlanAction.mutate(undefined)}
        >
          <Field
            id="vps-plan-name"
            label={t("common.name")}
            value={vpsPlanName}
            onChange={setVpsPlanName}
            required
          />
          <Field
            id="vps-plan-cores"
            label={t("common.cores")}
            type="number"
            value={vpsPlanCores}
            onChange={setVpsPlanCores}
            required
          />
          <Field
            id="vps-plan-memory"
            label={t("admin.platform.memoryMb")}
            type="number"
            value={vpsPlanMemory}
            onChange={setVpsPlanMemory}
            required
          />
          <Field
            id="vps-plan-disk"
            label={t("admin.platform.diskGb")}
            type="number"
            value={vpsPlanDisk}
            onChange={setVpsPlanDisk}
            required
          />
          <Field
            id="vps-plan-bandwidth"
            label={t("admin.platform.bandwidthGb")}
            type="number"
            value={vpsPlanBandwidth}
            onChange={setVpsPlanBandwidth}
            required
          />
          <Field
            id="vps-plan-reinstall"
            label={t("admin.platform.reinstallLimit")}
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
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.cores"), render: (row) => row.resources.cores },
            {
              header: t("common.memory"),
              render: (row) => row.resources.memory_mb,
            },
            {
              header: t("servers.detail.disk"),
              render: (row) => row.resources.disk_gb,
            },
            {
              header: t("common.enabled"),
              render: (row) => (
                <Badge variant={row.enabled ? "default" : "outline"}>
                  {row.enabled ? t("common.yes") : t("common.no")}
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
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.platform.plansUser")}
        error={userPlans.error ?? createUserPlanAction.error}
      >
        <FormRow
          submit={t("admin.platform.createUserPlan")}
          pending={createUserPlanAction.isPending}
          onSubmit={() => createUserPlanAction.mutate(undefined)}
        >
          <Field
            id="user-plan-name"
            label={t("common.name")}
            value={userPlanName}
            onChange={setUserPlanName}
            required
          />
        </FormRow>
        <DataTable
          rows={userPlans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("admin.platform.maxServers"),
              render: (row) => row.caps.max_servers ?? t("common.unlimited"),
            },
          ]}
        />
      </Section>
    </div>
  )
}
