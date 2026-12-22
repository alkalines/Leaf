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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Badge } from "@/components/ui/badge"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction, useList } from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { NodeRestrictionField } from "./node-restriction-field"
import { AdminPageHeader } from "./common"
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
    // server-paging: allowed — node options for the database host form
    () => fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 200 }),
    editor !== null && canReadNodes,
  )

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
    () =>
      tableColumns<DatabaseHostView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "address",
          title: "Address",
          cell: (row) => `${row.hostname}:${row.port}`,
        },
        {
          id: "username",
          accessorKey: "username",
          title: "User",
          cell: (row) => row.username,
        },
        {
          id: "databases",
          title: "Databases",
          cell: (row) =>
            `${row.database_count} / ${
              row.max_databases === 0 ? "unlimited" : row.max_databases
            }`,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) =>
            row.full ? (
              <Badge variant="destructive">full</Badge>
            ) : (
              <Badge variant="outline">available</Badge>
            ),
        },
        {
          id: "nodes",
          title: "Nodes",
          cell: (row) => row.nodes.join(", ") || "global",
        },
      ]),
    [],
  )

  const failure = create.error ?? update.error ?? remove.error
  const editing = editor?.host ?? null
  const saving = editing ? update : create

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Databases"
        description="Database hosts, their limits, credentials, and region or node associations."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Databases"
        hideTitle
        columns={columns}
        getRowId={(host) => host.id}
        getRowLabel={(host) => host.name}
        queryKey={["admin", "database-hosts"]}
        query={(request) =>
          fetchPage<DatabaseHostView>("/api/v1/database-hosts", request)
        }
        searchPlaceholder="Search databases…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "hostname", label: "Hostname", type: "text" },
        ]}
        actions={
          canCreate
            ? [
                {
                  label: "Add database",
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
        title={editing ? `Edit ${editing.name}` : "Add database"}
        description="Register a database host and associate it with regions, nodes, or both."
        submitLabel={editing ? "Save database" : "Add database"}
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
        <NodeRestrictionField
          id="db-host-nodes"
          label="Regions and nodes"
          nodes={nodes.data ?? []}
          selected={draft.nodes}
          onChange={(nodes) => setDraft({ ...draft, nodes })}
          loading={nodes.isPending}
          allowCustom={!canReadNodes}
        />
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete database host"
        description={
          <>
            Delete {deleting?.name}? Databases provisioned on it are not
            removed.
          </>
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
