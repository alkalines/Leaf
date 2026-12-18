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

export const Route = createFileRoute("/_app/admin/backups")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["backup list"])
  },
  component: BackupsScreen,
})

function BackupsScreen() {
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

    return data ?? []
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
  const createDestination = useAction(async () => {
    await createBackupDestination({
      body: {
        name: destName,
        kind: destKind,
        directory: destDirectory,
        ...(destBucket === "" ? {} : { bucket: destBucket }),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [planName, setPlanName] = useText()
  const [planType, setPlanType] = useText("full")
  const [planTarget, setPlanTarget] = useText()
  const [planCron, setPlanCron] = useText("0 0 * * *")
  const [planTime, setPlanTime] = useText("00:00")
  const [planRotation, setPlanRotation] = useText("3")
  const createPlan = useAction(async () => {
    await createBackupPlan({
      body: {
        name: planName,
        backup_type: planType,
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
        title="Backups"
        description="Backup hosts, destinations, plans, settings, history, orphaned backups, and panel backups."
      />

      <Section
        title="Destinations"
        error={
          destinations.error ??
          createDestination.error ??
          removeDestination.error ??
          testDestination.error
        }
      >
        <FormRow
          submit="Add destination"
          pending={createDestination.isPending}
          onSubmit={() => createDestination.mutate(undefined)}
        >
          <Field
            id="dest-name"
            label="Name"
            value={destName}
            onChange={setDestName}
            required
          />
          <Field
            id="dest-kind"
            label="Kind"
            value={destKind}
            onChange={setDestKind}
            required
          />
          <Field
            id="dest-directory"
            label="Directory"
            value={destDirectory}
            onChange={setDestDirectory}
            required
          />
          <Field
            id="dest-bucket"
            label="Bucket"
            value={destBucket}
            onChange={setDestBucket}
          />
        </FormRow>
        <DataTable
          rows={destinations.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Kind", render: (row) => row.kind },
            { header: "Directory", render: (row) => row.directory },
            { header: "Bucket", render: (row) => row.bucket },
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
                    disabled={testDestination.isPending}
                    onClick={() => testDestination.mutate(row.id)}
                  >
                    Test
                  </Button>
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={removeDestination.isPending}
                    onClick={() => removeDestination.mutate(row.id)}
                  >
                    Delete
                  </Button>
                </span>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Backup plans"
        error={plans.error ?? createPlan.error ?? removePlan.error}
      >
        <FormRow
          submit="Create plan"
          pending={createPlan.isPending}
          onSubmit={() => createPlan.mutate(undefined)}
        >
          <Field
            id="backup-plan-name"
            label="Name"
            value={planName}
            onChange={setPlanName}
            required
          />
          <Field
            id="backup-plan-type"
            label="Type"
            value={planType}
            onChange={setPlanType}
            required
          />
          <Field
            id="backup-plan-target"
            label="Target"
            value={planTarget}
            onChange={setPlanTarget}
            required
          />
          <Field
            id="backup-plan-cron"
            label="Frequency cron"
            value={planCron}
            onChange={setPlanCron}
            required
          />
          <Field
            id="backup-plan-time"
            label="Run time"
            value={planTime}
            onChange={setPlanTime}
            required
          />
          <Field
            id="backup-plan-rotation"
            label="Rotation"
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
            { header: "Name", render: (row) => row.name },
            { header: "Type", render: (row) => row.backup_type },
            { header: "Target", render: (row) => row.target },
            { header: "Cron", render: (row) => row.frequency_cron },
            { header: "Run time", render: (row) => row.run_time },
            { header: "Rotation", render: (row) => row.rotation },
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

      <Section title="Backup history" error={history.error}>
        <DataTable
          rows={history.data ?? []}
          rowKey={(row, index) => `${row.backup.id}-${index}`}
          columns={[
            { header: "Server", render: (row) => row.server_name },
            { header: "Type", render: (row) => row.backup.backup_type },
            { header: "Status", render: (row) => row.backup.status },
            { header: "Created", render: (row) => row.backup.created_at },
            { header: "Size", render: (row) => row.backup.size_bytes },
          ]}
        />
      </Section>

      <Section
        title="Panel backups"
        error={panelBackups.error ?? recordPanel.error}
      >
        <FormRow
          submit="Record backup"
          pending={recordPanel.isPending}
          onSubmit={() => recordPanel.mutate(undefined)}
        >
          <Field
            id="panel-backup-location"
            label="Location"
            value={backupLocation}
            onChange={setBackupLocation}
            required
          />
          <Field
            id="panel-backup-size"
            label="Size bytes"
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
            { header: "Created", render: (row) => row.created_at },
            { header: "Location", render: (row) => row.location },
            { header: "Size", render: (row) => row.size_bytes },
          ]}
        />
      </Section>
      <BackupHostsSection />
      <BackupSettingsSection />
      <OrphanedBackupsSection />
    </div>
  )
}
