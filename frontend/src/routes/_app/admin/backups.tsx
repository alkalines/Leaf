import { createFileRoute } from "@tanstack/react-router"
import {
  createBackupDestination,
  createBackupPlan,
  deleteBackupDestination,
  deleteBackupPlan,
  listBackupDestinations,
  listBackupHistory,
  listBackupPlans,
  listPanelBackups,
  recordPanelBackup,
  testBackupDestination,
} from "@/client"
import {
  BackupHostsSection,
  BackupSettingsSection,
  OrphanedBackupsSection,
} from "@/components/admin/backup-extra"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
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

export const Route = createFileRoute("/_app/admin/backups")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["backup list"])
  },
  component: BackupsScreen,
})

function BackupsScreen() {
  const { t } = useTranslation()
  const destinations = useList(["backups", "destinations"], async () => {
    const { data } = await listBackupDestinations({ throwOnError: true })

    return data?.data ?? []
  })
  const plans = useList(["backups", "plans"], async () => {
    const { data } = await listBackupPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const history = useList(["backups", "history"], async () => {
    const { data } = await listBackupHistory({ throwOnError: true })

    return data?.data ?? []
  })
  const panelBackups = useList(["backups", "panel"], async () => {
    const { data } = await listPanelBackups({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [
    ["backups", "destinations"],
    ["backups", "plans"],
    ["backups", "history"],
    ["backups", "panel"],
  ]

  const removeDestination = useAction(
    (id: string) =>
      deleteBackupDestination({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const testDestination = useAction(
    (id: string) => testBackupDestination({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removePlan = useAction(
    (id: string) => deleteBackupPlan({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [backupLocation, setBackupLocation] = useText()
  const [backupSize, setBackupSize] = useText("0")
  const recordPanel = useAction(async () => {
    await recordPanelBackup({
      body: {
        location: backupLocation,
        size_bytes: Number(backupSize),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [destName, setDestName] = useText()
  const [destKind, setDestKind] = useText("local")
  const [destDirectory, setDestDirectory] = useText()
  const [destBucket, setDestBucket] = useText()
  const [destCredentials, setDestCredentials] = useText()
  const createDestination = useAction(async () => {
    await createBackupDestination({
      body: {
        name: destName,
        kind: destKind,
        directory: destDirectory,
        ...(destBucket === "" ? {} : { bucket: destBucket }),
        ...(destCredentials === "" ? {} : { credentials: destCredentials }),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [planName, setPlanName] = useText()
  const [planType, setPlanType] = useText("full")
  const [planTarget, setPlanTarget] = useText()
  const [planCron, setPlanCron] = useText("0 0 * * *")
  const [planTime, setPlanTime] = useText("00:00")
  const [planScheme, setPlanScheme] = useText("always_full")
  const [planRotation, setPlanRotation] = useText("3")
  const createPlan = useAction(async () => {
    await createBackupPlan({
      body: {
        name: planName,
        backup_type: planType,
        scheme: planScheme,
        target: planTarget,
        frequency_cron: planCron,
        run_time: planTime,
        rotation: Number(planRotation),
        compression: true,
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.backups.title")}
        description={t("admin.backups.description")}
      />

      <Section
        title={t("admin.backups.destinations")}
        error={
          destinations.error ??
          createDestination.error ??
          removeDestination.error ??
          testDestination.error
        }
      >
        <FormRow
          submit={t("admin.backups.addDestination")}
          pending={createDestination.isPending}
          onSubmit={() => createDestination.mutate(undefined)}
        >
          <Field
            id="dest-name"
            label={t("common.name")}
            value={destName}
            onChange={setDestName}
            required
          />
          <Field
            id="dest-kind"
            label={t("common.kind")}
            value={destKind}
            onChange={setDestKind}
            required
          />
          <Field
            id="dest-directory"
            label={t("admin.backups.directory")}
            value={destDirectory}
            onChange={setDestDirectory}
            required
          />
          <Field
            id="dest-bucket"
            label={t("admin.backups.bucket")}
            value={destBucket}
            onChange={setDestBucket}
          />
          <Field
            id="dest-credentials"
            label={t("admin.backups.credentials")}
            type="password"
            value={destCredentials}
            onChange={setDestCredentials}
          />
        </FormRow>
        <DataTable
          rows={destinations.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.kind"), render: (row) => row.kind },
            {
              header: t("admin.backups.directory"),
              render: (row) => row.directory,
            },
            { header: t("admin.backups.bucket"), render: (row) => row.bucket },
            {
              header: t("admin.backups.credentials"),
              render: (row) =>
                row.has_credentials
                  ? t("admin.backups.stored")
                  : t("common.none"),
            },
            {
              header: "",
              render: (row) => (
                <span className="flex gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={testDestination.isPending}
                    onClick={() => testDestination.mutate(row.id)}
                  >
                    {t("common.test")}
                  </Button>
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={removeDestination.isPending}
                    onClick={() => removeDestination.mutate(row.id)}
                  >
                    {t("common.delete")}
                  </Button>
                </span>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.backups.plans")}
        error={plans.error ?? createPlan.error ?? removePlan.error}
      >
        <FormRow
          submit={t("admin.backups.createPlan")}
          pending={createPlan.isPending}
          onSubmit={() => createPlan.mutate(undefined)}
        >
          <Field
            id="backup-plan-name"
            label={t("common.name")}
            value={planName}
            onChange={setPlanName}
            required
          />
          <Field
            id="backup-plan-type"
            label={t("common.type")}
            value={planType}
            onChange={setPlanType}
            required
          />
          <Field
            id="backup-plan-target"
            label={t("common.target")}
            value={planTarget}
            onChange={setPlanTarget}
            required
          />
          <Field
            id="backup-plan-cron"
            label={t("admin.backups.frequencyCron")}
            value={planCron}
            onChange={setPlanCron}
            required
          />
          <Field
            id="backup-plan-scheme"
            label={t("admin.backups.scheme")}
            value={planScheme}
            onChange={setPlanScheme}
            required
          />
          <Field
            id="backup-plan-time"
            label={t("admin.backups.runTime")}
            value={planTime}
            onChange={setPlanTime}
            required
          />
          <Field
            id="backup-plan-rotation"
            label={t("admin.backups.rotation")}
            type="number"
            value={planRotation}
            onChange={setPlanRotation}
            required
          />
        </FormRow>
        <DataTable
          rows={plans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.type"), render: (row) => row.backup_type },
            { header: t("common.target"), render: (row) => row.target },
            {
              header: t("admin.backups.cron"),
              render: (row) => row.frequency_cron,
            },
            {
              header: t("admin.backups.runTime"),
              render: (row) => row.run_time,
            },
            {
              header: t("admin.backups.rotation"),
              render: (row) => row.rotation,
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

      <Section title={t("admin.backups.history")} error={history.error}>
        <DataTable
          rows={history.data ?? []}
          rowKey={(row, index) => `${row.backup.id}-${index}`}
          columns={[
            {
              header: t("admin.backups.server"),
              render: (row) => row.server_name,
            },
            {
              header: t("common.type"),
              render: (row) => row.backup.backup_type,
            },
            { header: t("common.status"), render: (row) => row.backup.status },
            {
              header: t("common.created"),
              render: (row) => row.backup.created_at,
            },
            {
              header: t("common.size"),
              render: (row) => row.backup.size_bytes,
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.backups.panelBackups")}
        error={panelBackups.error ?? recordPanel.error}
      >
        <FormRow
          submit={t("admin.backups.recordBackup")}
          pending={recordPanel.isPending}
          onSubmit={() => recordPanel.mutate(undefined)}
        >
          <Field
            id="panel-backup-location"
            label={t("admin.backups.location")}
            value={backupLocation}
            onChange={setBackupLocation}
            required
          />
          <Field
            id="panel-backup-size"
            label={t("common.sizeBytes")}
            type="number"
            value={backupSize}
            onChange={setBackupSize}
            required
          />
        </FormRow>
        <DataTable
          rows={panelBackups.data ?? []}
          rowKey={(row, index) => `${row.created_at}-${index}`}
          columns={[
            { header: t("common.created"), render: (row) => row.created_at },
            {
              header: t("admin.backups.location"),
              render: (row) => row.location,
            },
            { header: t("common.size"), render: (row) => row.size_bytes },
          ]}
        />
      </Section>
      <BackupHostsSection />
      <BackupSettingsSection />
      <OrphanedBackupsSection />
    </div>
  )
}
