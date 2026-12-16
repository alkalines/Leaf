import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import {
  listRoles,
  listUsers,
  type RoleView,
  removeUser,
  sendUserPasswordReset,
  type UserView,
  updateUser,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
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
import { assignRoleToUser, unassignRoleFromUser } from "./role-sdk"

type ProfileDraft = {
  email: string
  username: string
}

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
  const [editing, setEditing] = useState<UserView | null>(null)
  const [profile, setProfile] = useState<ProfileDraft>({
    email: "",
    username: "",
  })
  const [roleTarget, setRoleTarget] = useState<UserView | null>(null)
  const [roleId, setRoleId] = useState("")
  const [message, setMessage] = useState<string | null>(null)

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

  const saveProfile = useMutation({
    mutationFn: async (input: { id: string; draft: ProfileDraft }) => {
      const { data } = await updateUser({
        path: { id: input.id },
        body: {
          email: input.draft.email,
          username:
            input.draft.username.trim() === ""
              ? undefined
              : input.draft.username,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setEditing(null)
      setMessage("Account updated.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const toggleAdmin = useMutation({
    mutationFn: async (input: { id: string; isAdmin: boolean }) => {
      await updateUser({
        path: { id: input.id },
        body: { is_admin: input.isAdmin },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMessage("Administrator capability updated.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const toggleManaged = useMutation({
    mutationFn: async (input: { id: string; managed: boolean }) => {
      await updateUser({
        path: { id: input.id },
        body: { externally_managed: input.managed },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMessage("Account access updated.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const assign = useMutation({
    mutationFn: async (input: { userId: string; roleId: string }) => {
      await assignRoleToUser(input.userId, input.roleId)
    },
    onSuccess: () => {
      setRoleTarget(null)
      setRoleId("")
      setMessage("Role assigned.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const unassign = useMutation({
    mutationFn: async (input: { userId: string; roleId: string }) => {
      await unassignRoleFromUser(input.userId, input.roleId)
    },
    onSuccess: () => {
      setMessage("Role removed.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const reset = useMutation({
    mutationFn: async (id: string) => {
      await sendUserPasswordReset({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setMessage("Password reset link sent.")
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeUser({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setMessage("Account removed.")
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const failure =
    saveProfile.error ??
    toggleAdmin.error ??
    toggleManaged.error ??
    assign.error ??
    unassign.error ??
    reset.error ??
    remove.error

  const roleByName = new Map(
    (roles.data ?? []).map((role: RoleView) => [role.name, role]),
  )
  const assignedRoles = (user: UserView) =>
    user.roles
      .map((name) => roleByName.get(name))
      .filter((role): role is RoleView => role !== undefined)
  const availableRoles = roleTarget
    ? (roles.data ?? []).filter(
        (role: RoleView) =>
          !role.built_in && !roleTarget.roles.includes(role.name),
      )
    : []

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Users"
        description="Accounts, roles, and access."
      />

      <ErrorAlert error={failure} />
      <StatusMessage message={message} />

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Account</TableHead>
            <TableHead>Roles</TableHead>
            <TableHead>2FA</TableHead>
            <TableHead>Status</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {(users.data ?? []).map((user) => (
            <TableRow key={user.id}>
              <TableCell>
                <p className="font-medium">{user.email}</p>
                {user.username ? (
                  <p className="text-xs text-muted-foreground">
                    {user.username}
                  </p>
                ) : null}
              </TableCell>
              <TableCell>
                <div className="flex flex-wrap gap-1">
                  {user.roles.length === 0 ? (
                    <span className="text-xs text-muted-foreground">
                      No roles
                    </span>
                  ) : (
                    user.roles.map((role) => (
                      <Badge key={role} variant="secondary">
                        {role}
                      </Badge>
                    ))
                  )}
                </div>
              </TableCell>
              <TableCell>{user.two_factor_active ? "on" : "off"}</TableCell>
              <TableCell>
                <div className="flex flex-wrap gap-1">
                  {user.is_admin ? (
                    <Badge variant="default">administrator</Badge>
                  ) : (
                    <Badge variant="outline">user</Badge>
                  )}
                  {user.externally_managed ? (
                    <Badge variant="secondary">locked</Badge>
                  ) : null}
                </div>
              </TableCell>
              <TableCell>
                <div className="flex flex-nowrap gap-2">
                  {canUpdate ? (
                    <>
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => {
                          setEditing(user)
                          setProfile({
                            email: user.email,
                            username: user.username ?? "",
                          })
                        }}
                      >
                        Edit
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={toggleAdmin.isPending}
                        onClick={() => {
                          setMessage(null)
                          toggleAdmin.mutate({
                            id: user.id,
                            isAdmin: !user.is_admin,
                          })
                        }}
                      >
                        {user.is_admin ? "Revoke admin" : "Make admin"}
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={toggleManaged.isPending}
                        onClick={() => {
                          setMessage(null)
                          toggleManaged.mutate({
                            id: user.id,
                            managed: !user.externally_managed,
                          })
                        }}
                      >
                        {user.externally_managed ? "Unlock" : "Disable"}
                      </Button>
                    </>
                  ) : null}
                  {canAssign ? (
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => {
                        setRoleTarget(user)
                        setRoleId("")
                      }}
                    >
                      Assign role
                    </Button>
                  ) : null}
                  {canReset ? (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={reset.isPending}
                      onClick={() => {
                        setMessage(null)
                        reset.mutate(user.id)
                      }}
                    >
                      Reset password
                    </Button>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => {
                        setMessage(null)
                        remove.mutate(user.id)
                      }}
                    >
                      Remove
                    </Button>
                  ) : null}
                </div>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>

      {editing ? (
        <Dialog open onOpenChange={(open) => !open && setEditing(null)}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Edit account</DialogTitle>
              <DialogDescription>
                Change the address and username used to sign in.
              </DialogDescription>
            </DialogHeader>
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                setMessage(null)
                saveProfile.mutate({ id: editing.id, draft: profile })
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="edit-user-email">Email</Label>
                <Input
                  id="edit-user-email"
                  type="email"
                  required
                  value={profile.email}
                  onChange={(event) =>
                    setProfile({ ...profile, email: event.target.value })
                  }
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="edit-user-username">Username</Label>
                <Input
                  id="edit-user-username"
                  value={profile.username}
                  onChange={(event) =>
                    setProfile({ ...profile, username: event.target.value })
                  }
                />
              </div>
              <DialogFooter>
                <Button type="submit" disabled={saveProfile.isPending}>
                  {saveProfile.isPending ? "Saving" : "Save"}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        </Dialog>
      ) : null}

      {roleTarget ? (
        <Dialog open onOpenChange={(open) => !open && setRoleTarget(null)}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Assign role</DialogTitle>
              <DialogDescription>
                Choose a role for {roleTarget.email}. Its permissions take
                effect immediately.
              </DialogDescription>
            </DialogHeader>
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                if (roleId !== "") {
                  setMessage(null)
                  assign.mutate({ userId: roleTarget.id, roleId })
                }
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="assign-role-select">Role</Label>
                <Select value={roleId} onValueChange={setRoleId}>
                  <SelectTrigger id="assign-role-select" className="w-full">
                    <SelectValue placeholder="Pick a role" />
                  </SelectTrigger>
                  <SelectContent>
                    {availableRoles.map((role: RoleView) => (
                      <SelectItem key={role.id} value={role.id}>
                        {role.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <div className="flex flex-wrap gap-2">
                {assignedRoles(roleTarget).map((role) => (
                  <Button
                    key={role.id}
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={unassign.isPending}
                    onClick={() => {
                      setMessage(null)
                      unassign.mutate({
                        userId: roleTarget.id,
                        roleId: role.id,
                      })
                    }}
                  >
                    Remove {role.name}
                  </Button>
                ))}
              </div>
              <DialogFooter>
                <Button
                  type="submit"
                  disabled={assign.isPending || roleId === ""}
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
