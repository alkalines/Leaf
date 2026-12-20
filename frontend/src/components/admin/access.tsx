import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  createRole,
  listPermissions,
  type NodeView,
  type RoleView,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import {
  formatAdminPermission,
  formatPermissionLabel,
  type PermissionGroup,
} from "@/components/interface/permission-list"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Badge } from "@/components/ui/badge"
import { tableColumns } from "@/features/admin/columns"
import { useQueryData } from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"

import { AdminPageHeader } from "./common"
import { hasPermission, ROOT_ADMIN_PERMISSION } from "./permissions"
import { adminKeys } from "./query-keys"
import { type RoleDraft, RoleEditorSheet } from "./role-editor"
import { deleteRoleById, updateRoleById } from "./role-sdk"

/// A role row with the user assignment count the roles endpoint returns.
type RoleRow = RoleView & { assigned_users?: number }

export function AdminAccessScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canCreate = account ? hasPermission(account, "role create") : false
  const canUpdate = account ? hasPermission(account, "role update") : false
  const canDelete = account ? hasPermission(account, "role delete") : false

  const [editor, setEditor] = useState<{ role: RoleView | null } | null>(null)
  const [deleting, setDeleting] = useState<RoleView | null>(null)

  const permissions = useQueryData(adminKeys.permissions, async () => {
    const { data } = await listPermissions({ throwOnError: true })
    return data
  })

  const nodes = useQuery({
    queryKey: adminKeys.roleNodes,
    // server-paging: allowed — node options for the role restriction field
    queryFn: () => fetchAllPages<NodeView>("/api/v1/nodes", { perPage: 100 }),
    enabled: editor !== null,
  })

  const save = useMutation({
    mutationFn: async (input: { id: string | null; draft: RoleDraft }) => {
      const body = {
        name: input.draft.name,
        permissions: input.draft.permissions,
        node_ids: input.draft.nodeIds.length === 0 ? null : input.draft.nodeIds,
      }

      if (input.id === null) {
        const { data } = await createRole({
          body,
          throwOnError: true,
        })

        return data
      }

      return updateRoleById(input.id, body)
    },
    onSuccess: () => {
      setEditor(null)
      toast.success("Role saved.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.roles })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await deleteRoleById(id)
    },
    onSuccess: () => {
      setDeleting(null)
      toast.success("Role deleted.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.roles })
    },
  })

  const permissionGroups = useMemo<PermissionGroup[]>(() => {
    const groups = permissions.data?.groups ?? []

    return groups
      .map((group) => ({
        id: group.resource,
        label: formatPermissionLabel(group.resource),
        permissions: group.permissions
          .filter((permission) => permission !== ROOT_ADMIN_PERMISSION)
          .map((permission) => ({
            value: permission,
            label: formatAdminPermission(permission, group.resource),
          })),
      }))
      .filter((group) => group.permissions.length > 0)
  }, [permissions.data])

  const roleColumns = useMemo<ColumnDef<DataGridFeatures, RoleRow>[]>(
    () =>
      tableColumns<RoleRow>([
        {
          id: "name",
          accessorKey: "name",
          title: "Role",
          cell: (row) => (
            <div className="flex items-center gap-2">
              <span className="font-medium">{row.name}</span>
              {row.built_in ? (
                <Badge variant="secondary">Permanent</Badge>
              ) : null}
            </div>
          ),
          primary: true,
          sorting: true,
        },
        {
          id: "permissions",
          title: "Permissions",
          cell: (row) => {
            if (row.built_in) {
              return "All permissions"
            }

            const count = row.permissions.length

            return `${count} ${count === 1 ? "permission" : "permissions"}`
          },
        },
        {
          id: "users",
          title: "Users",
          cell: (row) => {
            const count = row.assigned_users ?? 0

            return `${count} ${count === 1 ? "user" : "users"}`
          },
        },
        {
          id: "nodes",
          title: "Nodes",
          cell: (row) => {
            const count = row.node_ids?.length ?? 0

            if (count === 0) {
              return "Unrestricted"
            }

            return `${count} ${count === 1 ? "node" : "nodes"}`
          },
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Access Control"
        description="Admin roles and their permissions."
      />

      <ErrorAlert error={remove.error} />

      <ResourceTable
        title="Roles"
        description="Assign roles to accounts from the Users screen."
        columns={roleColumns}
        getRowId={(role) => role.id}
        getRowLabel={(role) => role.name}
        queryKey={adminKeys.roles}
        query={(request) => fetchPage<RoleRow>("/api/v1/roles", request)}
        searchPlaceholder="Search roles…"
        filters={[
          { key: "name", label: "Role", type: "text" },
          { key: "permissions", label: "Permissions", type: "text" },
          { key: "assigned_users", label: "Users", type: "text" },
          { key: "node_ids", label: "Nodes", type: "text" },
        ]}
        rowActions={(role) => {
          const actions: RowAction[] = []
          if (canUpdate && !role.built_in) {
            actions.push({
              label: "Edit",
              icon: Pencil,
              onSelect: () => setEditor({ role }),
            })
          }
          if (canDelete && !role.built_in) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(role),
            })
          }
          return actions
        }}
        actions={
          canCreate
            ? [
                {
                  label: "New role",
                  icon: Plus,
                  onClick: () => setEditor({ role: null }),
                },
              ]
            : undefined
        }
      />

      {editor ? (
        <RoleEditorSheet
          key={editor.role?.id ?? "new"}
          role={editor.role}
          open
          onOpenChange={(open) => {
            if (!open) setEditor(null)
          }}
          groups={permissionGroups}
          permissionsLoading={permissions.isPending}
          permissionsError={permissions.error}
          nodes={nodes.data ?? []}
          nodesLoading={nodes.isPending}
          nodesError={nodes.error}
          pending={save.isPending}
          error={save.error}
          onSubmit={(draft) =>
            save.mutate({ id: editor.role?.id ?? null, draft })
          }
        />
      ) : null}

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete role"
        description={
          <>
            Delete {deleting?.name}? Accounts holding it lose its permissions.
          </>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) remove.mutate(deleting.id)
        }}
      />
    </div>
  )
}
