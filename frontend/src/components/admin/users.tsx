import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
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
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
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
  const [creating, setCreating] = useState(false)
  const [createDraft, setCreateDraft] = useState<CreateDraft>(emptyCreateDraft)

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
      setCreating(false)
      setCreateDraft(emptyCreateDraft)
      toast.success("Account created.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const roles = useQuery({
    queryKey: adminKeys.roles,
    enabled: canAssign,
    queryFn: async () => {
      try {
        const { data } = await listRoles({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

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
    () => [
      {
        accessorKey: "email",
        id: "account",
        header: ({ column }) => (
          <DataGridColumnHeader title="Account" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex items-center gap-2.5">
            <UserAvatar user={row.original} className="size-7" />
            <div className="min-w-0 space-y-px">
              <p className="truncate font-medium">{row.original.email}</p>
              {row.original.username ? (
                <p className="truncate text-xs text-muted-foreground">
                  {row.original.username}
                </p>
              ) : null}
            </div>
          </div>
        ),
        minSize: 220,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "roles",
        header: ({ column }) => (
          <DataGridColumnHeader title="Roles" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex flex-wrap gap-1">
            {row.original.roles.length === 0 ? (
              <span className="text-xs text-muted-foreground">No roles</span>
            ) : (
              row.original.roles.map((role) => (
                <Badge key={role} variant="secondary">
                  {role}
                </Badge>
              ))
            )}
          </div>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "two_factor",
        header: ({ column }) => (
          <DataGridColumnHeader title="2FA" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.two_factor_active ? "on" : "off"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex flex-wrap gap-1">
            {row.original.is_admin ? (
              <Badge variant="default">administrator</Badge>
            ) : (
              <Badge variant="outline">user</Badge>
            )}
            {row.original.externally_managed ? (
              <Badge variant="secondary">locked</Badge>
            ) : null}
          </div>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
                    setCreateDraft(emptyCreateDraft)
                    setCreating(true)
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="create-user-email">Email</Label>
          <Input
            id="create-user-email"
            type="email"
            required
            value={createDraft.email}
            onChange={(event) =>
              setCreateDraft({ ...createDraft, email: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="create-user-username">Username</Label>
          <Input
            id="create-user-username"
            value={createDraft.username}
            onChange={(event) =>
              setCreateDraft({ ...createDraft, username: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="create-user-password">Password</Label>
          <Input
            id="create-user-password"
            type="password"
            required
            value={createDraft.password}
            onChange={(event) =>
              setCreateDraft({ ...createDraft, password: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="create-user-display">Display name</Label>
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
        </div>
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

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete account</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.email}? This cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) remove.mutate(deleting.id)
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
