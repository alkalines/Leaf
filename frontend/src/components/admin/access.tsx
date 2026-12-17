import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import { toast } from "sonner"
import {
  createRole,
  listPermissions,
  listRoles,
  listUsers,
  type RoleView,
  type UserView,
} from "@/client"
import { UserAvatar } from "@/components/auth/user/user-avatar"
import { DataGridCard } from "@/components/data-grid"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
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

  const roles = useQuery({
    queryKey: adminKeys.roles,
    queryFn: async () => {
      try {
        const { data } = await listRoles({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const users = useQuery({
    queryKey: keys.users,
    enabled: canAssign,
    queryFn: async () => {
      try {
        const { data } = await listUsers({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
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
    ? (roles.data ?? []).filter(
        (role: RoleView) =>
          !role.built_in && !assignTarget.roles.includes(role.name),
      )
    : []

  const roleColumns: ColumnDef<DataGridFeatures, RoleView>[] = [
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
        <DataGridColumnHeader title="Permissions" column={column} visibility />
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
        <div className="flex flex-nowrap gap-2">
          {canUpdate && !row.original.built_in ? (
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                setEditor({ role: row.original })
                setDraft(roleDraft(row.original))
              }}
            >
              Edit
            </Button>
          ) : null}
          {canDelete && !row.original.built_in ? (
            <Button
              variant="destructive"
              size="sm"
              disabled={remove.isPending}
              onClick={() => {
                remove.mutate(row.original.id)
              }}
            >
              Delete
            </Button>
          ) : null}
        </div>
      ),
      size: 180,
      enableSorting: false,
      enableHiding: false,
      enableResizing: false,
    },
  ]

  const assignmentColumns: ColumnDef<DataGridFeatures, UserView>[] = [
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
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            setAssignTarget(row.original)
            setAssignRoleId("")
          }}
        >
          Assign role
        </Button>
      ),
      size: 140,
      enableSorting: false,
      enableHiding: false,
      enableResizing: false,
    },
  ]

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

      <DataGridCard
        title="Roles"
        description="Permission sets assignable to accounts."
        columns={roleColumns}
        data={roles.data ?? []}
        getRowId={(role) => role.id}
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
        <DataGridCard
          title="Assignments"
          description="Accounts and the roles they currently hold."
          columns={assignmentColumns}
          data={users.data ?? []}
          getRowId={(user) => user.id}
        />
      ) : null}

      {editor ? (
        <Dialog open onOpenChange={(open) => !open && setEditor(null)}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>
                {editor.role ? "Edit role" : "New role"}
              </DialogTitle>
              <DialogDescription>
                Choose the permissions this role grants and optionally limit it
                to nodes.
              </DialogDescription>
            </DialogHeader>
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                save.mutate({
                  id: editor.role?.id ?? null,
                  draft,
                })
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
                                onCheckedChange={() =>
                                  togglePermission(permission)
                                }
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

              <DialogFooter>
                <Button type="submit" disabled={save.isPending}>
                  {save.isPending ? "Saving" : "Save"}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        </Dialog>
      ) : null}

      {assignTarget ? (
        <Dialog open onOpenChange={(open) => !open && setAssignTarget(null)}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Assign role</DialogTitle>
              <DialogDescription>
                Choose a role for {assignTarget.email}.
              </DialogDescription>
            </DialogHeader>
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                if (assignRoleId !== "") {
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
              <DialogFooter>
                <Button
                  type="submit"
                  disabled={assign.isPending || assignRoleId === ""}
                >
                  {assign.isPending ? "Assigning" : "Assign"}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        </Dialog>
      ) : null}
    </div>
  )
}
