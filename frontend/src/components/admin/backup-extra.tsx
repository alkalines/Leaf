import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Trash2 } from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import { toast } from "sonner"
import {
  type BackupHostSchemaView,
  type BackupHostView,
  type BackupView,
  createBackupHost,
  createServerFromBackup,
  deleteBackupHost,
  getBackupSettings,
  type NodeView,
  saveBackupSettings,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import {
  ErrorAlert,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useQueryData,
} from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"
import { useSession } from "@/features/sessions/hooks"

import { hasPermission } from "./permissions"

type BackupHostDraft = {
  name: string
  schema: string
  nodes: string[]
  configuration: string
}

const emptyHostDraft: BackupHostDraft = {
  name: "",
  schema: "node_local",
  nodes: [],
  configuration: "",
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

/// Backup hosts with their storage schema, node associations, and
/// configuration.
export function BackupHostsSection() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "backup create") : false
  const canDelete = account ? hasPermission(account, "backup delete") : false
  const {
    open: creating,
    setOpen: setCreating,
    draft,
    setDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyHostDraft)
  const [deleting, setDeleting] = useState<BackupHostView | null>(null)

  const schemas = useList(["backups", "host-schemas"], () =>
    fetchAllPages<BackupHostSchemaView>("/api/v1/backup-hosts/schemas", {
      perPage: 200,
    }),
  )
  const canReadNodes = account ? hasPermission(account, "node list") : false
  const nodes = useList(
    ["backups", "node-options"],
    () => fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 200 }),
    creating && canReadNodes,
  )
  const nodeOptions = (nodes.data ?? []).map((node) => ({
    value: node.id,
    label: node.name,
  }))

  const invalidate = [["backups", "hosts"]]
  const create = useAction(async (input: BackupHostDraft) => {
    await createBackupHost({
      body: {
        name: input.name,
        schema: input.schema,
        nodes: input.nodes,
        configuration: parseConfiguration(input.configuration),
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteBackupHost({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const columns = useMemo<ColumnDef<DataGridFeatures, BackupHostView>[]>(
    () =>
      tableColumns<BackupHostView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "schema",
          accessorKey: "schema",
          title: "Schema",
          cell: (row) => row.schema,
        },
        {
          id: "scope",
          title: "Scope",
          cell: (row) => (row.global ? "global" : "nodes"),
        },
        {
          id: "nodes",
          title: "Nodes",
          cell: (row) => row.nodes.join(", ") || "all",
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={create.error ?? remove.error} />
      <ResourceTable
        title="Backup hosts"
        description="Storage hosts for node-local and S3-compatible backups."
        columns={columns}
        getRowId={(host) => host.id}
        getRowLabel={(host) => host.name}
        queryKey={["backups", "hosts"]}
        query={(request) =>
          fetchPage<BackupHostView>("/api/v1/backup-hosts", request)
        }
        searchPlaceholder="Search backup hosts…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "schema", label: "Schema", type: "text" },
        ]}
        actions={
          canCreate
            ? [
                {
                  label: "Create host",
                  icon: Plus,
                  onClick: () => {
                    openSheet()
                  },
                },
              ]
            : []
        }
        showRowActions={canDelete}
        rowActions={(host) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(host),
            },
          ]
          return actions
        }}
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create host"
        description="Register a storage host for backups."
        submitLabel="Create host"
        pending={create.isPending}
        error={create.error ?? schemas.error}
        onSubmit={() =>
          create.mutate(draft, {
            onSuccess: () => {
              closeSheet()
            },
          })
        }
      >
        <Field
          id="backup-host-name"
          label="Name"
          value={draft.name}
          onChange={(name) => setDraft({ ...draft, name })}
          required
        />
        <MultiValueInput
          id="backup-host-nodes"
          label="Nodes (empty = global)"
          value={draft.nodes}
          onChange={(nodes) => setDraft({ ...draft, nodes })}
          options={nodeOptions}
          allowCustom={!canReadNodes}
          placeholder="Add node…"
        />
        <Field id="backup-host-schema" label="Schema">
          <SelectInput
            id="backup-host-schema"
            value={draft.schema}
            onChange={(schema) => setDraft({ ...draft, schema })}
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
            value={draft.configuration}
            onChange={(event) =>
              setDraft({ ...draft, configuration: event.target.value })
            }
          />
        </Field>
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete backup host"
        description={
          <>Delete {deleting?.name}? Existing backup archives are untouched.</>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) {
            remove.mutate(deleting.id, {
              onSuccess: () => setDeleting(null),
            })
          }
        }}
      />
    </div>
  )
}

/// Backup selection, throttle, and pruning settings.
export function BackupSettingsSection() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "backup update") : false
  const [pruneAge, setPruneAge] = useState("0")
  const [randomHost, setRandomHost] = useState(false)
  const [throttleLimit, setThrottleLimit] = useState("0")
  const [throttlePeriod, setThrottlePeriod] = useState("0")

  const settings = useQueryData(["backups", "settings"], async () => {
    const { data } = await getBackupSettings({ throwOnError: true })
    return data
  })

  useEffect(() => {
    if (!settings.data) {
      return
    }
    setPruneAge(String(settings.data.prune_age_seconds))
    setRandomHost(settings.data.random_host_selection)
    setThrottleLimit(String(settings.data.throttle?.limit ?? 0))
    setThrottlePeriod(String(settings.data.throttle?.period_seconds ?? 0))
  }, [settings.data])

  const save = useMutation({
    mutationFn: async () => {
      const { data } = await saveBackupSettings({
        body: {
          prune_age_seconds: Number(pruneAge),
          random_host_selection: randomHost,
          throttle_limit: Number(throttleLimit),
          throttle_period_seconds: Number(throttlePeriod),
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["backups", "settings"], data)
      toast.success("Backup settings saved.")
    },
  })

  const failure = settings.error ?? save.error

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />
      <SettingsGroup
        title="Backup settings"
        description="Selection and pruning."
      >
        <SettingsRow
          title="Prune age"
          description="Seconds an in-progress backup may run before it is marked failed."
          htmlFor="backup-prune-age"
        >
          <Input
            id="backup-prune-age"
            type="number"
            className="w-32"
            value={pruneAge}
            disabled={!canUpdate}
            onChange={(event) => setPruneAge(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Random host selection"
          description="Allow a node without an associated host to use a global host."
          htmlFor="backup-random-host"
        >
          <Switch
            id="backup-random-host"
            checked={randomHost}
            disabled={!canUpdate}
            onCheckedChange={setRandomHost}
          />
        </SettingsRow>
        <SettingsRow
          title="Throttle limit"
          description="Backup creations allowed in the period; zero disables the throttle."
          htmlFor="backup-throttle-limit"
        >
          <Input
            id="backup-throttle-limit"
            type="number"
            className="w-32"
            value={throttleLimit}
            disabled={!canUpdate}
            onChange={(event) => setThrottleLimit(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Throttle period"
          description="Throttle window in seconds."
          htmlFor="backup-throttle-period"
        >
          <Input
            id="backup-throttle-period"
            type="number"
            className="w-32"
            value={throttlePeriod}
            disabled={!canUpdate}
            onChange={(event) => setThrottlePeriod(event.target.value)}
          />
        </SettingsRow>
      </SettingsGroup>
      <div className="flex justify-end">
        <Button
          type="button"
          disabled={!canUpdate || save.isPending}
          onClick={() => save.mutate(undefined)}
        >
          {save.isPending ? "Saving..." : "Save backup settings"}
        </Button>
      </div>
    </div>
  )
}

/// Backups whose server was deleted with keep-backups requested.
export function OrphanedBackupsSection() {
  const account = useSession().data
  const canCreateServer = account
    ? hasPermission(account, "server create")
    : false
  const [targetBackup, setTargetBackup] = useState<BackupView | null>(null)
  const [nodeId, setNodeId] = useState("")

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
    [["backups", "orphaned"], ["servers"]],
  )

  const columns = useMemo<ColumnDef<DataGridFeatures, BackupView>[]>(
    () =>
      tableColumns<BackupView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "status",
          accessorKey: "status",
          title: "Status",
          cell: (row) => row.status,
        },
        {
          id: "size_bytes",
          accessorKey: "size_bytes",
          title: "Size",
          cell: (row) => row.size_bytes,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ResourceTable
        title="Orphaned backups"
        description="Successful backups kept after their server was deleted."
        columns={columns}
        getRowId={(backup) => backup.id}
        getRowLabel={(backup) => backup.name}
        queryKey={["backups", "orphaned"]}
        query={(request) =>
          fetchPage<BackupView>("/api/v1/backups/orphaned", request)
        }
        searchPlaceholder="Search orphaned backups…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "status", label: "Status", type: "text" },
        ]}
        showRowActions={canCreateServer}
        rowActions={(backup) => [
          {
            label: "Create server",
            icon: Plus,
            onSelect: () => {
              setNodeId("")
              setTargetBackup(backup)
            },
          },
        ]}
      />

      <FormSheet
        open={targetBackup !== null}
        onOpenChange={(open) => !open && setTargetBackup(null)}
        title="Create server from backup"
        description={`Restore ${targetBackup?.name ?? "backup"} onto a node.`}
        submitLabel="Create server"
        pending={createServer.isPending}
        error={createServer.error}
        onSubmit={() => {
          if (targetBackup) {
            createServer.mutate(
              { backupId: targetBackup.id, nodeId },
              { onSuccess: () => setTargetBackup(null) },
            )
          }
        }}
      >
        <Field
          id="orphan-node-id"
          label="Target node id for restored servers"
          value={nodeId}
          onChange={setNodeId}
          required
        />
      </FormSheet>
    </div>
  )
}
