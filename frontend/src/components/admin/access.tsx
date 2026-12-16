import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import {
  createRole,
  listPermissions,
  listRoles,
  listUsers,
  type RoleView,
  type UserView,
} from "@/client"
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert, StatusMessage } from "./common"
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
  const [message, setMessage] = useState<string | null>(null)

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
      setMessage("Role saved.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.roles })
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await deleteRoleById(id)
    },
    onSuccess: () => {
      setMessage("Role deleted.")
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
      setMessage("Role assigned.")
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
      <StatusMessage message={message} />

      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-semibold">Roles</h2>
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Name</TableHead>
              <TableHead>Permissions</TableHead>
              <TableHead>Node restriction</TableHead>
              <TableHead />
            </TableRow>
          </TableHeader>
          <TableBody>
            {(roles.data ?? []).map((role: RoleView) => (
              <TableRow key={role.id}>
                <TableCell className="font-medium">
                  <div className="flex items-center gap-2">
                    {role.name}
                    {role.built_in ? (
                      <Badge variant="secondary">built-in</Badge>
                    ) : null}
                  </div>
                </TableCell>
                <TableCell>
                  <span className="text-xs text-muted-foreground">
                    {role.permissions.length} granted
                  </span>
                </TableCell>
                <TableCell>
                  {role.node_ids && role.node_ids.length > 0
                    ? role.node_ids.join(", ")
                    : "unrestricted"}
                </TableCell>
                <TableCell>
                  <div className="flex flex-nowrap gap-2">
                    {canUpdate && !role.built_in ? (
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => {
                          setEditor({ role })
                          setDraft(roleDraft(role))
                        }}
                      >
                        Edit
                      </Button>
                    ) : null}
                    {canDelete && !role.built_in ? (
                      <Button
                        variant="destructive"
                        size="sm"
                        disabled={remove.isPending}
                        onClick={() => {
                          setMessage(null)
                          remove.mutate(role.id)
                        }}
                      >
                        Delete
                      </Button>
                    ) : null}
                  </div>
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </section>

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
        <section className="flex flex-col gap-2">
          <h2 className="text-sm font-semibold">Assignments</h2>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Account</TableHead>
                <TableHead>Roles</TableHead>
                <TableHead />
              </TableRow>
            </TableHeader>
            <TableBody>
              {(users.data ?? []).map((user: UserView) => (
                <TableRow key={user.id}>
                  <TableCell className="font-medium">{user.email}</TableCell>
                  <TableCell>{user.roles.join(", ") || "none"}</TableCell>
                  <TableCell>
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => {
                        setAssignTarget(user)
                        setAssignRoleId("")
                      }}
                    >
                      Assign role
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </section>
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
                setMessage(null)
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
                  setMessage(null)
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
