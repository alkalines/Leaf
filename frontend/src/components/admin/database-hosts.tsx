import type { ColumnDef } from "@tanstack/react-table"
import { Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createDatabaseHost,
  type DatabaseHostView,
  deleteDatabaseHost,
  type NodeView,
  updateDatabaseHost,
} from "@/client"
import { MultiValueInput } from "@/components/interface/multi-value-input"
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
import { Badge } from "@/components/ui/badge"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction, useList } from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"

type HostDraft = {
  name: string
  hostname: string
  port: string
  username: string
  password: string
  maxDatabases: string
  nodes: string[]
}

const emptyHostDraft: HostDraft = {
  name: "",
  hostname: "",
  port: "3306",
  username: "",
  password: "",
  maxDatabases: "0",
  nodes: [],
}

function draftFromHost(host: DatabaseHostView): HostDraft {
  return {
    name: host.name,
    hostname: host.hostname,
    port: String(host.port),
    username: host.username,
    password: "",
    maxDatabases: String(host.max_databases),
    nodes: host.nodes,
  }
}

/// Database hosts where servers' databases are provisioned.
export function DatabaseHostsScreen() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "database create") : false
  const canUpdate = account ? hasPermission(account, "database update") : false
  const canDelete = account ? hasPermission(account, "database delete") : false

  const [editor, setEditor] = useState<{
    host: DatabaseHostView | null
  } | null>(null)
  const [draft, setDraft] = useState<HostDraft>(emptyHostDraft)
  const [deleting, setDeleting] = useState<DatabaseHostView | null>(null)
  const canReadNodes = account ? hasPermission(account, "node list") : false
  const nodes = useList(
    ["admin", "database-hosts", "node-options"],
    () => fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 200 }),
    editor !== null && canReadNodes,
  )
  const nodeOptions = (nodes.data ?? []).map((node) => ({
    value: node.id,
    label: node.name,
  }))

  const invalidate = [["admin", "database-hosts"]]
  const create = useAction(async (input: HostDraft) => {
    await createDatabaseHost({
      body: {
        name: input.name,
        hostname: input.hostname.trim(),
        port: Number(input.port),
        username: input.username,
        password: input.password,
        max_databases: Number(input.maxDatabases),
        nodes: input.nodes,
      },
      throwOnError: true,
    })
  }, invalidate)
  const update = useAction(async (input: { id: string; draft: HostDraft }) => {
    await updateDatabaseHost({
      path: { id: input.id },
      body: {
        name: input.draft.name,
        hostname: input.draft.hostname.trim(),
        port: Number(input.draft.port),
        username: input.draft.username,
        password:
          input.draft.password.trim() === "" ? undefined : input.draft.password,
        max_databases: Number(input.draft.maxDatabases),
        nodes: input.draft.nodes,
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteDatabaseHost({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const columns = useMemo<ColumnDef<DataGridFeatures, DatabaseHostView>[]>(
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
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => `${row.original.hostname}:${row.original.port}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "username",
        id: "username",
        header: ({ column }) => (
          <DataGridColumnHeader title="User" column={column} visibility />
        ),
        cell: ({ row }) => row.original.username,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "databases",
        header: ({ column }) => (
          <DataGridColumnHeader title="Databases" column={column} visibility />
        ),
        cell: ({ row }) =>
          `${row.original.database_count} / ${
            row.original.max_databases === 0
              ? "unlimited"
              : row.original.max_databases
          }`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.full ? (
            <Badge variant="destructive">full</Badge>
          ) : (
            <Badge variant="outline">available</Badge>
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "nodes",
        header: ({ column }) => (
          <DataGridColumnHeader title="Nodes" column={column} visibility />
        ),
        cell: ({ row }) => row.original.nodes.join(", ") || "global",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const failure = create.error ?? update.error ?? remove.error
  const editing = editor?.host ?? null
  const saving = editing ? update : create

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Databases"
        description="Database hosts, their limits, credentials, and node associations."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Database hosts"
        columns={columns}
        getRowId={(host) => host.id}
        getRowLabel={(host) => host.name}
        queryKey={["admin", "database-hosts"]}
        query={(request) =>
          fetchPage<DatabaseHostView>("/api/v1/database-hosts", request)
        }
        searchPlaceholder="Search database hosts…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "hostname", label: "Hostname", type: "text" },
        ]}
        actions={
          canCreate
            ? [
                {
                  label: "Create host",
                  icon: Plus,
                  onClick: () => {
                    setDraft(emptyHostDraft)
                    setEditor({ host: null })
                  },
                },
              ]
            : []
        }
        rowActions={(host) => {
          const actions: RowAction[] = []
          if (canUpdate) {
            actions.push({
              label: "Edit",
              icon: Pencil,
              onSelect: () => {
                setDraft(draftFromHost(host))
                setEditor({ host })
              },
            })
          }
          if (canDelete) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(host),
            })
          }
          return actions
        }}
      />

      <FormSheet
        open={editor !== null}
        onOpenChange={(open) => !open && setEditor(null)}
        title={editing ? `Edit ${editing.name}` : "Create database host"}
        description="Register a database host where servers' databases are provisioned."
        submitLabel={editing ? "Save host" : "Create host"}
        pending={saving.isPending}
        error={saving.error}
        onSubmit={() => {
          if (editing) {
            update.mutate(
              { id: editing.id, draft },
              { onSuccess: () => setEditor(null) },
            )
          } else {
            create.mutate(draft, { onSuccess: () => setEditor(null) })
          }
        }}
      >
        <Field
          id="db-host-name"
          label="Name"
          value={draft.name}
          onChange={(name) => setDraft({ ...draft, name })}
          required
        />
        <Field
          id="db-host-hostname"
          label="Hostname"
          value={draft.hostname}
          onChange={(hostname) => setDraft({ ...draft, hostname })}
          required
        />
        <Field
          id="db-host-port"
          label="Port"
          type="number"
          value={draft.port}
          onChange={(port) => setDraft({ ...draft, port })}
          required
        />
        <Field
          id="db-host-username"
          label="Admin username"
          value={draft.username}
          onChange={(username) => setDraft({ ...draft, username })}
          required
        />
        <Field
          id="db-host-password"
          label={editing ? "New password (optional)" : "Admin password"}
          type="password"
          value={draft.password}
          onChange={(password) => setDraft({ ...draft, password })}
          required={!editing}
        />
        <Field
          id="db-host-max"
          label="Max databases (0 = unlimited)"
          type="number"
          value={draft.maxDatabases}
          onChange={(maxDatabases) => setDraft({ ...draft, maxDatabases })}
        />
        <MultiValueInput
          id="db-host-nodes"
          label="Nodes"
          value={draft.nodes}
          onChange={(nodes) => setDraft({ ...draft, nodes })}
          options={nodeOptions}
          allowCustom={!canReadNodes}
          placeholder="Add node…"
        />
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete database host</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Databases provisioned on it are not
              removed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate(deleting.id, {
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
