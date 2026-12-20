import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { KeyRound, Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  listRoles,
  registerUser,
  removeUser,
  sendUserPasswordReset,
  type UserView,
} from "@/client"
import { UserAvatar } from "@/components/auth/user/user-avatar"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Badge } from "@/components/ui/badge"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useQueryData } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"

import { EditUserDialog } from "./user-edit-dialog"

const userId = (user: UserView) => user.id

type CreateDraft = {
  email: string
  username: string
  password: string
  displayName: string
  isAdmin: boolean
}

const emptyCreateDraft: CreateDraft = {
  email: "",
  username: "",
  password: "",
  displayName: "",
  isAdmin: false,
}

export function AdminUsersScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canUpdate = account ? hasPermission(account, "user update") : false
  const canCreate = account ? hasPermission(account, "user create") : false
  const canDelete = account ? hasPermission(account, "user delete") : false
  const canAssign = account ? hasPermission(account, "role assign") : false
  const canReset = account
    ? hasPermission(account, "user reset-password")
    : false
  const canEdit = canUpdate || canAssign
  const [editing, setEditing] = useState<UserView | null>(null)
  const [deleting, setDeleting] = useState<UserView | null>(null)
  const {
    open: creating,
    setOpen: setCreating,
    draft: createDraft,
    setDraft: setCreateDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyCreateDraft)

  const create = useMutation({
    mutationFn: async () => {
      await registerUser({
        body: {
          email: createDraft.email.trim(),
          username: createDraft.username.trim() || null,
          password: createDraft.password,
          display_name: createDraft.displayName.trim() || null,
          is_admin: createDraft.isAdmin,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      closeSheet()
      toast.success("Account created.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const roles = useQueryData(
    adminKeys.roles,
    async () => {
      const { data } = await listRoles({ throwOnError: true })
      return data?.data ?? []
    },
    { enabled: canAssign },
  )

  const reset = useMutation({
    mutationFn: async (id: string) => {
      await sendUserPasswordReset({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      toast.success("Password reset link sent.")
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeUser({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeleting(null)
      toast.success("Account removed.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const failure = create.error ?? reset.error ?? remove.error

  const columns = useMemo<ColumnDef<DataGridFeatures, UserView>[]>(
    () =>
      tableColumns<UserView>([
        {
          id: "account",
          accessorKey: "email",
          title: "Account",
          cell: (row) => (
            <div className="flex items-center gap-2.5">
              <UserAvatar user={row} className="size-7" />
              <div className="min-w-0 space-y-px">
                <p className="truncate font-medium">{row.email}</p>
                {row.username ? (
                  <p className="truncate text-xs text-muted-foreground">
                    {row.username}
                  </p>
                ) : null}
              </div>
            </div>
          ),
          primary: true,
          sorting: true,
          minSize: 220,
        },
        {
          id: "roles",
          title: "Roles",
          cell: (row) => (
            <div className="flex flex-wrap gap-1">
              {row.roles.length === 0 ? (
                <span className="text-xs text-muted-foreground">No roles</span>
              ) : (
                row.roles.map((role) => (
                  <Badge key={role} variant="secondary">
                    {role}
                  </Badge>
                ))
              )}
            </div>
          ),
        },
        {
          id: "two_factor",
          title: "2FA",
          cell: (row) => (row.two_factor_active ? "on" : "off"),
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => (
            <div className="flex flex-wrap gap-1">
              {row.is_admin ? (
                <Badge variant="default">administrator</Badge>
              ) : (
                <Badge variant="outline">user</Badge>
              )}
              {row.externally_managed ? (
                <Badge variant="secondary">locked</Badge>
              ) : null}
            </div>
          ),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Users"
        description="Accounts, roles, access, and account status."
      />
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Accounts"
        description="Every account in the installation."
        columns={columns}
        getRowId={userId}
        getRowLabel={(user) => user.email}
        queryKey={keys.users}
        query={(request) => fetchPage<UserView>("/api/v1/users", request)}
        searchPlaceholder="Search accounts…"
        filters={[
          { key: "email", label: "Account", type: "text" },
          { key: "username", label: "Username", type: "text" },
          { key: "roles", label: "Roles", type: "text" },
          { key: "two_factor_active", label: "2FA", type: "text" },
          { key: "is_admin", label: "Administrator", type: "text" },
          { key: "externally_managed", label: "Managed", type: "text" },
        ]}
        rowActions={(user) => {
          const actions: RowAction[] = []
          if (canEdit) {
            actions.push({
              label: "Edit",
              icon: Pencil,
              onSelect: () => setEditing(user),
            })
          }
          if (canReset) {
            actions.push({
              label: "Reset password",
              icon: KeyRound,
              onSelect: () => reset.mutate(user.id),
            })
          }
          if (canDelete) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(user),
            })
          }
          return actions
        }}
        actions={
          canCreate
            ? [
                {
                  label: "Add user",
                  icon: Plus,
                  onClick: () => {
                    openSheet()
                  },
                },
              ]
            : undefined
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add user"
        description="Create a panel account."
        submitLabel="Create"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
      >
        <Field id="create-user-email" label="Email">
          <Input
            id="create-user-email"
            type="email"
            required
            value={createDraft.email}
            onChange={(event) =>
              setCreateDraft({ ...createDraft, email: event.target.value })
            }
          />
        </Field>
        <Field id="create-user-username" label="Username">
          <Input
            id="create-user-username"
            value={createDraft.username}
            onChange={(event) =>
              setCreateDraft({ ...createDraft, username: event.target.value })
            }
          />
        </Field>
        <Field id="create-user-password" label="Password">
          <Input
            id="create-user-password"
            type="password"
            required
            value={createDraft.password}
            onChange={(event) =>
              setCreateDraft({ ...createDraft, password: event.target.value })
            }
          />
        </Field>
        <Field id="create-user-display" label="Display name">
          <Input
            id="create-user-display"
            value={createDraft.displayName}
            onChange={(event) =>
              setCreateDraft({
                ...createDraft,
                displayName: event.target.value,
              })
            }
          />
        </Field>
        <label
          htmlFor="create-user-admin"
          className="flex items-center gap-2 text-sm"
        >
          <Checkbox
            id="create-user-admin"
            checked={createDraft.isAdmin}
            onCheckedChange={(checked) =>
              setCreateDraft({ ...createDraft, isAdmin: checked === true })
            }
          />
          Administrator
        </label>
      </FormSheet>

      {editing ? (
        <EditUserDialog
          user={editing}
          roles={roles.data ?? []}
          canUpdate={canUpdate}
          canAssign={canAssign}
          onClose={() => setEditing(null)}
        />
      ) : null}

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete account"
        description={<>Delete {deleting?.email}? This cannot be undone.</>}
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) remove.mutate(deleting.id)
        }}
      />
    </div>
  )
}
