// server-paging: allowed — unified backups screen merges hosts, destinations, history, and orphans
import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { Archive, FlaskConical, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  type BackupHostSchemaView,
  type BackupHostView,
  type BackupView,
  createBackupDestination,
  createBackupHost,
  createServerFromBackup,
  deleteBackupDestination,
  deleteBackupHost,
  type DestinationView,
  type HistoryView,
  type NodeView,
  type PanelBackupView,
  recordPanelBackup,
  testBackupDestination,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { hasPermission } from "@/components/admin/permissions"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Badge } from "@/components/ui/badge"
import { Textarea } from "@/components/ui/textarea"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
  useList,
} from "@/features/admin/kit"
import {
  clientPage,
  fetchAllPages,
  fetchPage,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"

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

type HostDraft = {
  name: string
  schema: string
  nodes: string[]
  configuration: string
}

const emptyHostDraft: HostDraft = {
  name: "",
  schema: "node_local",
  nodes: [],
  configuration: "",
}

type PanelDraft = {
  location: string
  size: string
}

const emptyPanelDraft: PanelDraft = { location: "", size: "0" }

type BackupRowKind = "Host" | "Destination" | "Backup" | "Orphaned backup"

/// One row of the unified Server backups table. Exactly one source view is set
/// on rows that carry row actions, and the row kind decides which actions the
/// table offers.
type BackupRow = {
  id: string
  name: string
  kind: BackupRowKind
  target: string
  status: string
  size: string
  host?: BackupHostView
  destination?: DestinationView
  orphan?: BackupView
}

function formatBytes(bytes: number): string {
  return `${bytes} bytes`
}

function parseConfiguration(value: string): Record<string, string> {
  const configuration: Record<string, string> = {}
  for (const line of value.split("\n")) {
    const separator = line.indexOf("=")
    if (separator > 0) {
      configuration[line.slice(0, separator).trim()] = line
        .slice(separator + 1)
        .trim()
    }
  }
  return configuration
}

/// Read backup hosts, destinations, server backup history, and orphaned
/// backups as one client-paged table. Orphaned backups are removed from the
/// history rows so each backup appears once.
async function fetchServerBackupsPage(
  request: PageRequest,
): Promise<Page<BackupRow>> {
  try {
    const [hosts, destinations, history, orphaned] = await Promise.all([
      fetchAllPages<BackupHostView>("/api/v1/backup-hosts", { perPage: 100 }),
      fetchAllPages<DestinationView>("/api/v1/backups/servers", {
        perPage: 100,
      }),
      fetchAllPages<HistoryView>("/api/v1/backups/history", { perPage: 100 }),
      fetchAllPages<BackupView>("/api/v1/backups/orphaned", { perPage: 100 }),
    ])
    const orphanedIds = new Set(orphaned.map((backup) => backup.id))
    const rows: BackupRow[] = [
      ...hosts.map((host) => ({
        id: `host-${host.id}`,
        name: host.name,
        kind: "Host" as const,
        target: host.global ? "Global" : host.nodes.join(", ") || "—",
        status: host.schema,
        size: "—",
        host,
      })),
      ...destinations.map((destination) => ({
        id: `destination-${destination.id}`,
        name: destination.name,
        kind: "Destination" as const,
        target: destination.bucket
          ? `${destination.bucket}/${destination.directory}`
          : destination.directory,
        status: destination.has_credentials
          ? "Credentials stored"
          : "No credentials",
        size: "—",
        destination,
      })),
      ...history
        .filter((entry) => !orphanedIds.has(entry.backup.id))
        .map((entry) => ({
          id: `backup-${entry.backup.id}`,
          name: entry.backup.name,
          kind: "Backup" as const,
          target: entry.server_name || "—",
          status: entry.backup.status,
          size: formatBytes(entry.backup.size_bytes),
        })),
      ...orphaned.map((backup) => ({
        id: `orphan-${backup.id}`,
        name: backup.name,
        kind: "Orphaned backup" as const,
        target: backup.server_name ?? "—",
        status: backup.status,
        size: formatBytes(backup.size_bytes),
        orphan: backup,
      })),
    ]
    return clientPage(rows, request, (row) =>
      [row.name, row.kind, row.target, row.status, row.size].join(" "),
    )
  } catch (error) {
    throw toApiError(error)
  }
}

function BackupsScreen() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "backup create") : false
  const canDelete = account ? hasPermission(account, "backup delete") : false
  const canTest = account ? hasPermission(account, "backup view") : false
  const canCreateServer = account
    ? hasPermission(account, "server create")
    : false
  const canReadNodes = account ? hasPermission(account, "node list") : false

  const invalidate = [
    ["backups", "server-backups"],
    ["backups", "panel"],
    ["backups", "hosts"],
    ["backups", "destinations"],
    ["backups", "history"],
    ["backups", "orphaned"],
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
  const removeHost = useAction(
    (id: string) => deleteBackupHost({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const createServer = useAction(
    async (input: { backupId: string; nodeId: string }) => {
      await createServerFromBackup({
        path: { id: input.backupId },
        body: {
          node_id: input.nodeId.trim(),
          name: null,
        },
        throwOnError: true,
      })
    },
    invalidate,
  )

  const destinationSheet = useDraftSheet(emptyDestinationDraft)
  const createDestination = useAction(async () => {
    const draft = destinationSheet.draft
    await createBackupDestination({
      body: {
        name: draft.name,
        kind: draft.kind,
        directory: draft.directory,
        ...(draft.bucket === "" ? {} : { bucket: draft.bucket }),
        ...(draft.credentials === "" ? {} : { credentials: draft.credentials }),
      },
      throwOnError: true,
    })
  }, invalidate)
  const [deletingDestination, setDeletingDestination] =
    useState<DestinationView | null>(null)

  const hostSheet = useDraftSheet(emptyHostDraft)
  const createHost = useAction(async () => {
    const draft = hostSheet.draft
    await createBackupHost({
      body: {
        name: draft.name,
        schema: draft.schema,
        nodes: draft.nodes,
        configuration: parseConfiguration(draft.configuration),
      },
      throwOnError: true,
    })
  }, invalidate)
  const [deletingHost, setDeletingHost] = useState<BackupHostView | null>(null)

  const panelSheet = useDraftSheet(emptyPanelDraft)
  const recordPanel = useAction(async () => {
    const draft = panelSheet.draft
    await recordPanelBackup({
      body: {
        location: draft.location,
        size_bytes: Number(draft.size),
      },
      throwOnError: true,
    })
  }, invalidate)

  const orphanSheet = useDraftSheet({ nodeId: "" })
  const [orphanTarget, setOrphanTarget] = useState<BackupView | null>(null)

  const schemas = useList(
    ["backups", "host-schemas"],
    () =>
      fetchAllPages<BackupHostSchemaView>("/api/v1/backup-hosts/schemas", {
        perPage: 200,
      }),
    hostSheet.open,
  )
  const nodes = useList(
    ["backups", "node-options"],
    () => fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 200 }),
    hostSheet.open && canReadNodes,
  )
  const nodeOptions = (nodes.data ?? []).map((node) => ({
    value: node.id,
    label: node.name,
  }))

  const columns = useMemo<ColumnDef<DataGridFeatures, BackupRow>[]>(
    () =>
      tableColumns<BackupRow>([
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
          title: "Type",
          cell: (row) => <Badge variant="outline">{row.kind}</Badge>,
        },
        {
          id: "target",
          title: "Target",
          cell: (row) => row.target,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => row.status,
        },
        {
          id: "size",
          title: "Size",
          cell: (row) => row.size,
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
          cell: (row) => formatBytes(row.size_bytes),
        },
      ]),
    [],
  )

  const backupRowActions = (row: BackupRow): RowAction[] => {
    if (row.host) {
      if (!canDelete) {
        return []
      }
      const host = row.host

      return [
        {
          label: "Delete",
          icon: Trash2,
          destructive: true,
          onSelect: () => setDeletingHost(host),
        },
      ]
    }

    if (row.destination) {
      const destination = row.destination
      const actions: RowAction[] = []
      if (canTest) {
        actions.push({
          label: "Test",
          icon: FlaskConical,
          disabled: testDestination.isPending,
          onSelect: () => testDestination.mutate(destination.id),
        })
      }
      if (canDelete) {
        actions.push({
          label: "Delete",
          icon: Trash2,
          destructive: true,
          onSelect: () => setDeletingDestination(destination),
        })
      }
      return actions
    }

    if (row.orphan) {
      if (!canCreateServer) {
        return []
      }
      const orphan = row.orphan

      return [
        {
          label: "Create server",
          icon: Plus,
          onSelect: () => {
            orphanSheet.openSheet({ nodeId: "" })
            setOrphanTarget(orphan)
          },
        },
      ]
    }

    return []
  }

  const failure =
    createHost.error ??
    createDestination.error ??
    removeDestination.error ??
    testDestination.error ??
    removeHost.error ??
    recordPanel.error

  const headerActions = canCreate
    ? [
        {
          label: "Add host",
          icon: Plus,
          onClick: () => hostSheet.openSheet(),
        },
        {
          label: "Add destination",
          icon: Plus,
          onClick: () => destinationSheet.openSheet(),
        },
      ]
    : []

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Backups"
        description="Server backups and backend DB backups."
      />
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Server backups"
        description="Backup hosts, destinations, history, and orphaned backups."
        columns={columns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["backups", "server-backups"]}
        query={fetchServerBackupsPage}
        searchPlaceholder="Search server backups…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          {
            key: "kind",
            label: "Type",
            type: "select",
            options: [
              { value: "Host", label: "Host" },
              { value: "Destination", label: "Destination" },
              { value: "Backup", label: "Backup" },
              { value: "Orphaned backup", label: "Orphaned backup" },
            ],
          },
          { key: "target", label: "Target", type: "text" },
          { key: "status", label: "Status", type: "text" },
        ]}
        rowActions={backupRowActions}
        actions={headerActions}
      />

      <ResourceTable
        title="Backend DB backups"
        description="Panel database backup archives."
        columns={panelColumns}
        getRowId={(backup) =>
          `${backup.created_at}-${backup.location}-${backup.size_bytes}`
        }
        queryKey={["backups", "panel"]}
        query={(request) =>
          fetchPage<PanelBackupView>("/api/v1/backups/panel", request)
        }
        searchPlaceholder="Search backend DB backups…"
        filters={[
          { key: "location", label: "Location", type: "text" },
          { key: "created_at", label: "Created", type: "text" },
          { key: "size_bytes", label: "Size", type: "text" },
        ]}
        showRowActions={false}
        actions={
          canCreate
            ? [
                {
                  label: "Record backup",
                  icon: Archive,
                  onClick: () => panelSheet.openSheet(),
                },
              ]
            : []
        }
      />

      <FormSheet
        open={destinationSheet.open}
        onOpenChange={destinationSheet.setOpen}
        title="Add destination"
        description="Register a backup destination."
        submitLabel="Add destination"
        pending={createDestination.isPending}
        error={createDestination.error}
        onSubmit={() =>
          createDestination.mutate(undefined, {
            onSuccess: () => {
              destinationSheet.closeSheet()
            },
          })
        }
      >
        <Field
          id="dest-name"
          label="Name"
          value={destinationSheet.draft.name}
          onChange={(name) =>
            destinationSheet.setDraft({
              ...destinationSheet.draft,
              name,
            })
          }
          required
        />
        <Field
          id="dest-kind"
          label="Kind"
          value={destinationSheet.draft.kind}
          onChange={(kind) =>
            destinationSheet.setDraft({
              ...destinationSheet.draft,
              kind,
            })
          }
          required
        />
        <Field
          id="dest-directory"
          label="Directory"
          value={destinationSheet.draft.directory}
          onChange={(directory) =>
            destinationSheet.setDraft({
              ...destinationSheet.draft,
              directory,
            })
          }
          required
        />
        <Field
          id="dest-bucket"
          label="Bucket"
          value={destinationSheet.draft.bucket}
          onChange={(bucket) =>
            destinationSheet.setDraft({
              ...destinationSheet.draft,
              bucket,
            })
          }
        />
        <Field
          id="dest-credentials"
          label="Credentials"
          type="password"
          value={destinationSheet.draft.credentials}
          onChange={(credentials) =>
            destinationSheet.setDraft({
              ...destinationSheet.draft,
              credentials,
            })
          }
        />
      </FormSheet>

      <FormSheet
        open={hostSheet.open}
        onOpenChange={hostSheet.setOpen}
        title="Add host"
        description="Register a storage host for backups."
        submitLabel="Create host"
        pending={createHost.isPending}
        error={createHost.error ?? schemas.error}
        onSubmit={() =>
          createHost.mutate(undefined, {
            onSuccess: () => {
              hostSheet.closeSheet()
            },
          })
        }
      >
        <Field
          id="backup-host-name"
          label="Name"
          value={hostSheet.draft.name}
          onChange={(name) => hostSheet.setDraft({ ...hostSheet.draft, name })}
          required
        />
        <MultiValueInput
          id="backup-host-nodes"
          label="Nodes (empty = global)"
          value={hostSheet.draft.nodes}
          onChange={(nodes) =>
            hostSheet.setDraft({ ...hostSheet.draft, nodes })
          }
          options={nodeOptions}
          allowCustom={!canReadNodes}
          placeholder="Add node…"
        />
        <Field id="backup-host-schema" label="Schema">
          <SelectInput
            id="backup-host-schema"
            value={hostSheet.draft.schema}
            onChange={(schema) =>
              hostSheet.setDraft({ ...hostSheet.draft, schema })
            }
          >
            {(schemas.data ?? []).length === 0 ? (
              <SelectOption value="node_local">node_local</SelectOption>
            ) : (
              (schemas.data ?? []).map((entry) => (
                <SelectOption key={entry.name} value={entry.name}>
                  {entry.label}
                </SelectOption>
              ))
            )}
          </SelectInput>
        </Field>
        <Field
          id="backup-host-configuration"
          label="Configuration (Key = Value per line)"
        >
          <Textarea
            id="backup-host-configuration"
            rows={4}
            value={hostSheet.draft.configuration}
            onChange={(event) =>
              hostSheet.setDraft({
                ...hostSheet.draft,
                configuration: event.target.value,
              })
            }
          />
        </Field>
      </FormSheet>

      <FormSheet
        open={orphanTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setOrphanTarget(null)
            orphanSheet.closeSheet()
          }
        }}
        title="Create server from backup"
        description={`Restore ${orphanTarget?.name ?? "backup"} onto a node.`}
        submitLabel="Create server"
        pending={createServer.isPending}
        error={createServer.error}
        onSubmit={() => {
          if (orphanTarget) {
            createServer.mutate(
              { backupId: orphanTarget.id, nodeId: orphanSheet.draft.nodeId },
              {
                onSuccess: () => {
                  setOrphanTarget(null)
                  orphanSheet.closeSheet()
                },
              },
            )
          }
        }}
      >
        <Field
          id="orphan-node-id"
          label="Target node id for restored servers"
          value={orphanSheet.draft.nodeId}
          onChange={(nodeId) =>
            orphanSheet.setDraft({ ...orphanSheet.draft, nodeId })
          }
          required
        />
      </FormSheet>

      <FormSheet
        open={panelSheet.open}
        onOpenChange={panelSheet.setOpen}
        title="Record backup"
        description="Record a panel database backup."
        submitLabel="Record backup"
        pending={recordPanel.isPending}
        error={recordPanel.error}
        onSubmit={() =>
          recordPanel.mutate(undefined, {
            onSuccess: () => {
              panelSheet.closeSheet()
            },
          })
        }
      >
        <Field
          id="panel-backup-location"
          label="Location"
          value={panelSheet.draft.location}
          onChange={(location) =>
            panelSheet.setDraft({ ...panelSheet.draft, location })
          }
          required
        />
        <Field
          id="panel-backup-size"
          label="Size bytes"
          type="number"
          value={panelSheet.draft.size}
          onChange={(size) =>
            panelSheet.setDraft({ ...panelSheet.draft, size })
          }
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
        open={deletingHost !== null}
        onOpenChange={(open) => !open && setDeletingHost(null)}
        title="Delete backup host"
        description={
          <>
            Delete {deletingHost?.name}? Existing backup archives are untouched.
          </>
        }
        confirmLabel="Delete"
        pending={removeHost.isPending}
        onConfirm={() => {
          if (deletingHost) {
            removeHost.mutate(deletingHost.id, {
              onSuccess: () => setDeletingHost(null),
            })
          }
        }}
      />
    </div>
  )
}
