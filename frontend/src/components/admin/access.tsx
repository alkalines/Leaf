import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  createRole,
  listPermissions,
  type RoleView,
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
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"
import { assignRoleToUser, deleteRoleById, updateRoleById } from "./role-sdk"

type RoleDraft = {
  name: string
  permissions: string[]
  nodeIds: string[]
}

function roleDraft(role: RoleView | null): RoleDraft {
  return {
    name: role?.name ?? "",
    permissions: role?.permissions ?? [],
    nodeIds: role?.node_ids ?? [],
  }
}

export function AdminAccessScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canCreate = account ? hasPermission(account, "role create") : false
  const canUpdate = account ? hasPermission(account, "role update") : false
  const canDelete = account ? hasPermission(account, "role delete") : false
  const canAssign = account ? hasPermission(account, "role assign") : false

  const [editor, setEditor] = useState<{ role: RoleView | null } | null>(null)
  const [draft, setDraft] = useState<RoleDraft>(roleDraft(null))
  const [deleting, setDeleting] = useState<RoleView | null>(null)
  const [assignTarget, setAssignTarget] = useState<UserView | null>(null)
  const [assignRoleId, setAssignRoleId] = useState("")

  const permissions = useQuery({
    queryKey: adminKeys.permissions,
    queryFn: async () => {
      try {
        const { data } = await listPermissions({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const roleLookup = useQuery({
    queryKey: [...adminKeys.roles, "lookup"],
    queryFn: () =>
      fetchPage<RoleView>("/api/v1/roles", { page: 1, perPage: 100 }).then(
        (page) => page.data,
      ),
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
      void queryClient.invalidateQueries({ queryKey: keys.users })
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

  const assign = useMutation({
    mutationFn: async (input: { userId: string; roleId: string }) => {
      await assignRoleToUser(input.userId, input.roleId)
    },
    onSuccess: () => {
      setAssignTarget(null)
      setAssignRoleId("")
      toast.success("Role assigned.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const failure = save.error ?? remove.error ?? assign.error

  const togglePermission = (permission: string) => {
    setDraft((current) => ({
      ...current,
      permissions: current.permissions.includes(permission)
        ? current.permissions.filter((item) => item !== permission)
        : [...current.permissions, permission],
    }))
  }

  const assignableRoles = assignTarget
    ? (roleLookup.data ?? []).filter(
        (role: RoleView) =>
          !role.built_in && !assignTarget.roles.includes(role.name),
      )
    : []

  const roleColumns = useMemo<ColumnDef<DataGridFeatures, RoleView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Role" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex items-center gap-2">
            <span className="font-medium">{row.original.name}</span>
            {row.original.built_in ? (
              <Badge variant="secondary">built-in</Badge>
            ) : null}
          </div>
        ),
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "permissions",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Permissions"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => (
          <span className="text-xs text-muted-foreground">
            {row.original.permissions.length} granted
          </span>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "nodes",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Node restriction"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) =>
          row.original.node_ids && row.original.node_ids.length > 0
            ? row.original.node_ids.join(", ")
            : "unrestricted",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.name}
            actions={[
              ...(canUpdate && !row.original.built_in
                ? [
                    {
                      label: "Edit",
                      onSelect: () => {
                        setEditor({ role: row.original })
                        setDraft(roleDraft(row.original))
                      },
                    },
                  ]
                : []),
              ...(canDelete && !row.original.built_in
                ? [
                    {
                      label: "Delete",
                      destructive: true,
                      onSelect: () => {
                        setDeleting(row.original)
                      },
                    },
                  ]
                : []),
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [canUpdate, canDelete],
  )

  const assignmentColumns = useMemo<ColumnDef<DataGridFeatures, UserView>[]>(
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
            <span className="font-medium">{row.original.email}</span>
          </div>
        ),
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "roles",
        header: ({ column }) => (
          <DataGridColumnHeader title="Roles" column={column} visibility />
        ),
        cell: ({ row }) => row.original.roles.join(", ") || "none",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.email}
            actions={[
              {
                label: "Assign role",
                onSelect: () => {
                  setAssignTarget(row.original)
                  setAssignRoleId("")
                },
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Access Control"
        description="Roles, permissions, and assignments."
        actions={
          canCreate ? (
            <Button
              onClick={() => {
                setEditor({ role: null })
                setDraft(roleDraft(null))
              }}
            >
              New role
            </Button>
          ) : null
        }
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Roles"
        description="Permission sets assignable to accounts."
        columns={roleColumns}
        getRowId={(role) => role.id}
        queryKey={adminKeys.roles}
        query={(request) => fetchPage<RoleView>("/api/v1/roles", request)}
        searchPlaceholder="Search roles…"
      />

      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-semibold">Permission catalog</h2>
        <div className="grid gap-2 sm:grid-cols-2">
          {(permissions.data?.groups ?? []).map((group) => (
            <div key={group.resource} className="rounded-lg border p-3">
              <p className="text-sm font-medium">{group.resource}</p>
              <div className="mt-1 flex flex-wrap gap-1">
                {group.permissions.map((permission) => (
                  <Badge key={permission} variant="outline">
                    {permission}
                  </Badge>
                ))}
              </div>
            </div>
          ))}
        </div>
      </section>

      {canAssign ? (
        <ResourceTable
          title="Assignments"
          description="Accounts and the roles they currently hold."
          columns={assignmentColumns}
          getRowId={(user) => user.id}
          queryKey={keys.users}
          query={(request) => fetchPage<UserView>("/api/v1/users", request)}
          searchPlaceholder="Search accounts…"
        />
      ) : null}

      <FormSheet
        open={editor !== null}
        onOpenChange={(open) => {
          if (!open) setEditor(null)
        }}
        title={editor?.role ? "Edit role" : "New role"}
        description="Choose the permissions this role grants and optionally limit it to nodes."
        submitLabel="Save"
        pending={save.isPending}
        error={save.error}
        onSubmit={() => {
          if (editor) {
            save.mutate({ id: editor.role?.id ?? null, draft })
          }
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="role-name">Name</Label>
          <Input
            id="role-name"
            required
            value={draft.name}
            onChange={(event) =>
              setDraft({ ...draft, name: event.target.value })
            }
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <Label>Permissions</Label>
          <div className="max-h-56 overflow-y-auto rounded-lg border p-2">
            {(permissions.data?.groups ?? []).map((group) => (
              <div key={group.resource} className="mb-2">
                <p className="text-xs font-medium text-muted-foreground">
                  {group.resource}
                </p>
                <div className="flex flex-col gap-1">
                  {group.permissions.map((permission) => {
                    const id = `role-permission-${permission.replaceAll(" ", "-")}`

                    return (
                      <label
                        key={permission}
                        htmlFor={id}
                        className="flex items-center gap-2 text-sm"
                      >
                        <Checkbox
                          id={id}
                          checked={draft.permissions.includes(permission)}
                          onCheckedChange={() => togglePermission(permission)}
                        />
                        {permission}
                      </label>
                    )
                  })}
                </div>
              </div>
            ))}
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <Label htmlFor="role-nodes">
            Node restriction (comma-separated ids, blank for unrestricted)
          </Label>
          <Input
            id="role-nodes"
            value={draft.nodeIds.join(", ")}
            onChange={(event) =>
              setDraft({
                ...draft,
                nodeIds: event.target.value
                  .split(",")
                  .map((item) => item.trim())
                  .filter((item) => item !== ""),
              })
            }
          />
        </div>
      </FormSheet>

      <FormSheet
        open={assignTarget !== null}
        onOpenChange={(open) => {
          if (!open) setAssignTarget(null)
        }}
        title="Assign role"
        description={`Choose a role for ${assignTarget?.email ?? "this account"}.`}
        submitLabel="Assign"
        pending={assign.isPending}
        error={assign.error}
        onSubmit={() => {
          if (assignTarget && assignRoleId !== "") {
            assign.mutate({
              userId: assignTarget.id,
              roleId: assignRoleId,
            })
          }
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="access-assign-role">Role</Label>
          <Select value={assignRoleId} onValueChange={setAssignRoleId}>
            <SelectTrigger id="access-assign-role" className="w-full">
              <SelectValue placeholder="Pick a role" />
            </SelectTrigger>
            <SelectContent>
              {assignableRoles.map((role: RoleView) => (
                <SelectItem key={role.id} value={role.id}>
                  {role.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete role</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Accounts holding it lose its permissions.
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
