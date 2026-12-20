import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { Archive, FlaskConical, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  type BackupPlanView,
  createBackupDestination,
  createBackupPlan,
  type DestinationView,
  deleteBackupDestination,
  deleteBackupPlan,
  type HistoryView,
  type PanelBackupView,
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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"

export const Route = createFileRoute("/_app/admin/backups")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["backup list"])
  },
  component: BackupsScreen,
})

type DestinationDraft = {
  name: string
  kind: string
  directory: string
  bucket: string
  credentials: string
}

const emptyDestinationDraft: DestinationDraft = {
  name: "",
  kind: "local",
  directory: "",
  bucket: "",
  credentials: "",
}

type PlanDraft = {
  name: string
  type: string
  target: string
  cron: string
  scheme: string
  time: string
  rotation: string
}

const emptyPlanDraft: PlanDraft = {
  name: "",
  type: "full",
  target: "",
  cron: "0 0 * * *",
  scheme: "always_full",
  time: "00:00",
  rotation: "3",
}

type PanelDraft = {
  location: string
  size: string
}

const emptyPanelDraft: PanelDraft = { location: "", size: "0" }

function BackupsScreen() {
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

  const [creatingDestination, setCreatingDestination] = useState(false)
  const [destinationDraft, setDestinationDraft] = useState<DestinationDraft>(
    emptyDestinationDraft,
  )
  const [deletingDestination, setDeletingDestination] =
    useState<DestinationView | null>(null)
  const createDestination = useAction(async () => {
    await createBackupDestination({
      body: {
        name: destinationDraft.name,
        kind: destinationDraft.kind,
        directory: destinationDraft.directory,
        ...(destinationDraft.bucket === ""
          ? {}
          : { bucket: destinationDraft.bucket }),
        ...(destinationDraft.credentials === ""
          ? {}
          : { credentials: destinationDraft.credentials }),
      },
      throwOnError: true,
    })
  }, invalidate)

  const {
    open: creatingPlan,
    setOpen: setCreatingPlan,
    draft: planDraft,
    setDraft: setPlanDraft,
    openSheet: openPlanSheet,
    closeSheet: closePlanSheet,
  } = useDraftSheet(emptyPlanDraft)
  const [deletingPlan, setDeletingPlan] = useState<BackupPlanView | null>(null)
  const createPlan = useAction(async () => {
    await createBackupPlan({
      body: {
        name: planDraft.name,
        backup_type: planDraft.type,
        scheme: planDraft.scheme,
        target: planDraft.target,
        frequency_cron: planDraft.cron,
        run_time: planDraft.time,
        rotation: Number(planDraft.rotation),
        compression: true,
      },
      throwOnError: true,
    })
  }, invalidate)

  const {
    open: recordingPanel,
    setOpen: setRecordingPanel,
    draft: panelDraft,
    setDraft: setPanelDraft,
    openSheet: openPanelSheet,
    closeSheet: closePanelSheet,
  } = useDraftSheet(emptyPanelDraft)
  const recordPanel = useAction(async () => {
    await recordPanelBackup({
      body: {
        location: panelDraft.location,
        size_bytes: Number(panelDraft.size),
      },
      throwOnError: true,
    })
  }, invalidate)

  const destinationColumns = useMemo<
    ColumnDef<DataGridFeatures, DestinationView>[]
  >(
    () =>
      tableColumns<DestinationView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "kind",
          title: "Kind",
          cell: (row) => row.kind,
        },
        {
          id: "directory",
          title: "Directory",
          cell: (row) => row.directory,
        },
        {
          id: "bucket",
          title: "Bucket",
          cell: (row) => row.bucket,
        },
        {
          id: "credentials",
          title: "Credentials",
          cell: (row) => (row.has_credentials ? "stored" : "none"),
        },
      ]),
    [],
  )

  const planColumns = useMemo<ColumnDef<DataGridFeatures, BackupPlanView>[]>(
    () =>
      tableColumns<BackupPlanView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "backup_type",
          title: "Type",
          cell: (row) => row.backup_type,
        },
        {
          id: "target",
          title: "Target",
          cell: (row) => row.target,
        },
        {
          id: "frequency_cron",
          title: "Cron",
          cell: (row) => row.frequency_cron,
        },
        {
          id: "run_time",
          title: "Run time",
          cell: (row) => row.run_time,
        },
        {
          id: "rotation",
          title: "Rotation",
          cell: (row) => row.rotation,
        },
      ]),
    [],
  )

  const historyColumns = useMemo<ColumnDef<DataGridFeatures, HistoryView>[]>(
    () =>
      tableColumns<HistoryView>([
        {
          id: "server_name",
          accessorKey: "server_name",
          title: "Server",
          cell: (row) => <span className="font-medium">{row.server_name}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "backup_type",
          title: "Type",
          cell: (row) => row.backup.backup_type,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => row.backup.status,
        },
        {
          id: "created_at",
          title: "Created",
          cell: (row) => row.backup.created_at,
        },
        {
          id: "size_bytes",
          title: "Size",
          cell: (row) => row.backup.size_bytes,
        },
      ]),
    [],
  )

  const panelColumns = useMemo<ColumnDef<DataGridFeatures, PanelBackupView>[]>(
    () =>
      tableColumns<PanelBackupView>([
        {
          id: "created_at",
          accessorKey: "created_at",
          title: "Created",
          cell: (row) => <span className="font-medium">{row.created_at}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "location",
          title: "Location",
          cell: (row) => row.location,
        },
        {
          id: "size_bytes",
          title: "Size",
          cell: (row) => row.size_bytes,
        },
      ]),
    [],
  )

  const failure =
    createDestination.error ??
    removeDestination.error ??
    testDestination.error ??
    createPlan.error ??
    removePlan.error ??
    recordPanel.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Backups"
        description="Destinations, schedules, history, and panel backups."
      />
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Destinations"
        columns={destinationColumns}
        getRowId={(destination) => destination.id}
        getRowLabel={(destination) => destination.name}
        queryKey={["backups", "destinations"]}
        query={(request) =>
          fetchPage<DestinationView>("/api/v1/backups/servers", request)
        }
        searchPlaceholder="Search destinations…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "kind", label: "Kind", type: "text" },
          { key: "directory", label: "Directory", type: "text" },
          { key: "bucket", label: "Bucket", type: "text" },
          { key: "has_credentials", label: "Credentials", type: "text" },
        ]}
        rowActions={(destination) => {
          const actions: RowAction[] = [
            {
              label: "Test",
              icon: FlaskConical,
              disabled: testDestination.isPending,
              onSelect: () => testDestination.mutate(destination.id),
            },
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingDestination(destination),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add destination",
            icon: Plus,
            onClick: () => {
              setDestinationDraft(emptyDestinationDraft)
              setCreatingDestination(true)
            },
          },
        ]}
      />

      <ResourceTable
        title="Backup plans"
        columns={planColumns}
        getRowId={(plan) => plan.id}
        getRowLabel={(plan) => plan.name}
        queryKey={["backups", "plans"]}
        query={(request) =>
          fetchPage<BackupPlanView>("/api/v1/backups/plans", request)
        }
        searchPlaceholder="Search backup plans…"
        rowActions={(plan) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingPlan(plan),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add plan",
            icon: Plus,
            onClick: () => {
              openPlanSheet()
            },
          },
        ]}
      />

      <ResourceTable
        title="Backup history"
        columns={historyColumns}
        getRowId={(entry) =>
          `${entry.server_name}-${entry.backup.id}-${entry.backup.created_at}`
        }
        queryKey={["backups", "history"]}
        query={(request) =>
          fetchPage<HistoryView>("/api/v1/backups/history", request)
        }
        searchPlaceholder="Search backup history…"
        filters={[
          { key: "server_name", label: "Server", type: "text" },
          { key: "backup.backup_type", label: "Type", type: "text" },
          { key: "backup.status", label: "Status", type: "text" },
          { key: "backup.created_at", label: "Created", type: "text" },
          { key: "backup.size_bytes", label: "Size", type: "text" },
        ]}
        showRowActions={false}
      />

      <ResourceTable
        title="Panel backups"
        columns={panelColumns}
        getRowId={(backup) =>
          `${backup.created_at}-${backup.location}-${backup.size_bytes}`
        }
        queryKey={["backups", "panel"]}
        query={(request) =>
          fetchPage<PanelBackupView>("/api/v1/backups/panel", request)
        }
        searchPlaceholder="Search panel backups…"
        filters={[
          { key: "location", label: "Location", type: "text" },
          { key: "created_at", label: "Created", type: "text" },
          { key: "size_bytes", label: "Size", type: "text" },
        ]}
        showRowActions={false}
        actions={[
          {
            label: "Record backup",
            icon: Archive,
            onClick: () => {
              openPanelSheet()
            },
          },
        ]}
      />

      <FormSheet
        open={creatingDestination}
        onOpenChange={setCreatingDestination}
        title="Add destination"
        description="Register a backup destination."
        submitLabel="Add destination"
        pending={createDestination.isPending}
        error={createDestination.error}
        onSubmit={() =>
          createDestination.mutate(undefined, {
            onSuccess: () => {
              setCreatingDestination(false)
              setDestinationDraft(emptyDestinationDraft)
            },
          })
        }
      >
        <Field
          id="dest-name"
          label="Name"
          value={destinationDraft.name}
          onChange={(name) =>
            setDestinationDraft({ ...destinationDraft, name })
          }
          required
        />
        <Field
          id="dest-kind"
          label="Kind"
          value={destinationDraft.kind}
          onChange={(kind) =>
            setDestinationDraft({ ...destinationDraft, kind })
          }
          required
        />
        <Field
          id="dest-directory"
          label="Directory"
          value={destinationDraft.directory}
          onChange={(directory) =>
            setDestinationDraft({ ...destinationDraft, directory })
          }
          required
        />
        <Field
          id="dest-bucket"
          label="Bucket"
          value={destinationDraft.bucket}
          onChange={(bucket) =>
            setDestinationDraft({ ...destinationDraft, bucket })
          }
        />
        <Field
          id="dest-credentials"
          label="Credentials"
          type="password"
          value={destinationDraft.credentials}
          onChange={(credentials) =>
            setDestinationDraft({ ...destinationDraft, credentials })
          }
        />
      </FormSheet>

      <FormSheet
        open={creatingPlan}
        onOpenChange={setCreatingPlan}
        title="Add backup plan"
        description="Schedule automatic server backups."
        submitLabel="Create plan"
        pending={createPlan.isPending}
        error={createPlan.error}
        onSubmit={() =>
          createPlan.mutate(undefined, {
            onSuccess: () => {
              closePlanSheet()
            },
          })
        }
      >
        <Field
          id="backup-plan-name"
          label="Name"
          value={planDraft.name}
          onChange={(name) => setPlanDraft({ ...planDraft, name })}
          required
        />
        <Field
          id="backup-plan-type"
          label="Type"
          value={planDraft.type}
          onChange={(type) => setPlanDraft({ ...planDraft, type })}
          required
        />
        <Field
          id="backup-plan-target"
          label="Target"
          value={planDraft.target}
          onChange={(target) => setPlanDraft({ ...planDraft, target })}
          required
        />
        <Field
          id="backup-plan-cron"
          label="Frequency cron"
          value={planDraft.cron}
          onChange={(cron) => setPlanDraft({ ...planDraft, cron })}
          required
        />
        <Field
          id="backup-plan-scheme"
          label="Backup scheme"
          value={planDraft.scheme}
          onChange={(scheme) => setPlanDraft({ ...planDraft, scheme })}
          required
        />
        <Field
          id="backup-plan-time"
          label="Run time"
          value={planDraft.time}
          onChange={(time) => setPlanDraft({ ...planDraft, time })}
          required
        />
        <Field
          id="backup-plan-rotation"
          label="Rotation"
          type="number"
          value={planDraft.rotation}
          onChange={(rotation) => setPlanDraft({ ...planDraft, rotation })}
          required
        />
      </FormSheet>

      <FormSheet
        open={recordingPanel}
        onOpenChange={setRecordingPanel}
        title="Record backup"
        description="Record a panel database backup."
        submitLabel="Record backup"
        pending={recordPanel.isPending}
        error={recordPanel.error}
        onSubmit={() =>
          recordPanel.mutate(undefined, {
            onSuccess: () => {
              closePanelSheet()
            },
          })
        }
      >
        <Field
          id="panel-backup-location"
          label="Location"
          value={panelDraft.location}
          onChange={(location) => setPanelDraft({ ...panelDraft, location })}
          required
        />
        <Field
          id="panel-backup-size"
          label="Size bytes"
          type="number"
          value={panelDraft.size}
          onChange={(size) => setPanelDraft({ ...panelDraft, size })}
          required
        />
      </FormSheet>

      <ConfirmDialog
        open={deletingDestination !== null}
        onOpenChange={(open) => !open && setDeletingDestination(null)}
        title="Delete destination"
        description={
          <>
            Delete {deletingDestination?.name}? Backups already written there
            are untouched.
          </>
        }
        confirmLabel="Delete"
        pending={removeDestination.isPending}
        onConfirm={() => {
          if (deletingDestination) {
            removeDestination.mutate(deletingDestination.id, {
              onSuccess: () => setDeletingDestination(null),
            })
          }
        }}
      />

      <ConfirmDialog
        open={deletingPlan !== null}
        onOpenChange={(open) => !open && setDeletingPlan(null)}
        title="Delete plan"
        description={
          <>Delete {deletingPlan?.name}? Servers keep their existing backups.</>
        }
        confirmLabel="Delete"
        pending={removePlan.isPending}
        onConfirm={() => {
          if (deletingPlan) {
            removePlan.mutate(deletingPlan.id, {
              onSuccess: () => setDeletingPlan(null),
            })
          }
        }}
      />

      <BackupHostsSection />
      <BackupSettingsSection />
      <OrphanedBackupsSection />
    </div>
  )
}
