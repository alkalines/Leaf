import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import { toast } from "sonner"
import {
  listRoles,
  listUsers,
  removeUser,
  sendUserPasswordReset,
  type UserView,
} from "@/client"
import { UserAvatar } from "@/components/auth/user/user-avatar"
import { DataGridCard } from "@/components/data-grid"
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
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"
import { UserRowActions } from "./user-actions"
import { EditUserDialog } from "./user-edit-dialog"

const userId = (user: UserView) => user.id

export function AdminUsersScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canUpdate = account ? hasPermission(account, "user update") : false
  const canDelete = account ? hasPermission(account, "user delete") : false
  const canAssign = account ? hasPermission(account, "role assign") : false
  const canReset = account
    ? hasPermission(account, "user reset-password")
    : false
  const canEdit = canUpdate || canAssign
  const [editing, setEditing] = useState<UserView | null>(null)
  const [deleting, setDeleting] = useState<UserView | null>(null)

  const users = useQuery({
    queryKey: keys.users,
    queryFn: async () => {
      try {
        const { data } = await listUsers({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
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

  const failure = reset.error ?? remove.error
  const editingUser = editing
    ? ((users.data ?? []).find((user) => user.id === editing.id) ?? editing)
    : null

  const columns: ColumnDef<DataGridFeatures, UserView>[] = [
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
    {
      id: "actions",
      header: () => null,
      cell: ({ row }) => (
        <UserRowActions
          user={row.original}
          canEdit={canEdit}
          canReset={canReset}
          canDelete={canDelete}
          onEdit={(user) => {
            setEditing(user)
          }}
          onReset={(user) => {
            reset.mutate(user.id)
          }}
          onDelete={(user) => {
            setDeleting(user)
          }}
        />
      ),
      size: 56,
      enableSorting: false,
      enableHiding: false,
      enableResizing: false,
    },
  ]

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Users"
        description="Accounts, roles, access, and account status."
      />
      <ErrorAlert error={failure} />

      <DataGridCard
        title="Accounts"
        description="Every account in the installation."
        columns={columns}
        data={users.data ?? []}
        getRowId={userId}
      />

      {editingUser ? (
        <EditUserDialog
          user={editingUser}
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
