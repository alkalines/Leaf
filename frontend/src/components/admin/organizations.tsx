import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import {
  addOrganizationMember,
  adminDeleteOrganization,
  adminListOrganizations,
  listOrganizationInvitations,
  listOrganizationMembers,
  listUsers,
  type MemberView,
  type OrganizationView,
  removeOrganizationMember,
  updateOrganization,
  updateOrganizationMember,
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

const MEMBER_ROLES = ["owner", "admin", "member"] as const

export function AdminOrganizationsScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canUpdate = account
    ? hasPermission(account, "organization update")
    : false
  const canDelete = account
    ? hasPermission(account, "organization delete")
    : false
  const [selected, setSelected] = useState<OrganizationView | null>(null)
  const [draft, setDraft] = useState({ name: "", slug: "" })
  const [memberUserId, setMemberUserId] = useState("")
  const [memberRole, setMemberRole] = useState("member")
  const [message, setMessage] = useState<string | null>(null)

  const organizations = useQuery({
    queryKey: adminKeys.organizations,
    queryFn: async () => {
      try {
        const { data } = await adminListOrganizations({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const members = useQuery({
    queryKey: adminKeys.organizationMembers(selected?.id ?? ""),
    enabled: selected !== null,
    queryFn: async () => {
      try {
        const { data } = await listOrganizationMembers({
          path: { id: selected?.id ?? "" },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const invitations = useQuery({
    queryKey: adminKeys.organizationInvitations(selected?.id ?? ""),
    enabled: selected !== null,
    queryFn: async () => {
      try {
        const { data } = await listOrganizationInvitations({
          path: { id: selected?.id ?? "" },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const users = useQuery({
    queryKey: keys.users,
    enabled: selected !== null,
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
    mutationFn: async (input: {
      id: string
      draft: { name: string; slug: string }
    }) => {
      const { data } = await updateOrganization({
        path: { id: input.id },
        body: { name: input.draft.name, slug: input.draft.slug },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      setSelected(data)
      setMessage("Organization updated.")
      void queryClient.invalidateQueries({
        queryKey: adminKeys.organizations,
      })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await adminDeleteOrganization({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setSelected(null)
      setMessage("Organization deleted.")
      void queryClient.invalidateQueries({
        queryKey: adminKeys.organizations,
      })
    },
  })

  const addMember = useMutation({
    mutationFn: async (input: {
      organizationId: string
      userId: string
      role: string
    }) => {
      await addOrganizationMember({
        path: { id: input.organizationId },
        body: { user_id: input.userId, role: input.role },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMemberUserId("")
      setMessage("Member added.")
      if (selected) {
        void queryClient.invalidateQueries({
          queryKey: adminKeys.organizationMembers(selected.id),
        })
      }
    },
  })

  const changeMemberRole = useMutation({
    mutationFn: async (input: {
      organizationId: string
      userId: string
      role: string
    }) => {
      await updateOrganizationMember({
        path: { id: input.organizationId, user_id: input.userId },
        body: { role: input.role },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMessage("Member role updated.")
      if (selected) {
        void queryClient.invalidateQueries({
          queryKey: adminKeys.organizationMembers(selected.id),
        })
      }
    },
  })

  const removeMember = useMutation({
    mutationFn: async (input: { organizationId: string; userId: string }) => {
      await removeOrganizationMember({
        path: { id: input.organizationId, user_id: input.userId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMessage("Member removed.")
      if (selected) {
        void queryClient.invalidateQueries({
          queryKey: adminKeys.organizationMembers(selected.id),
        })
      }
    },
  })

  const failure =
    save.error ??
    remove.error ??
    addMember.error ??
    changeMemberRole.error ??
    removeMember.error

  const availableUsers = (users.data ?? []).filter(
    (user) =>
      !(members.data ?? []).some(
        (member: MemberView) => member.user_id === user.id,
      ),
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Organizations"
        description="Inspect organizations, their members, and their invitations."
      />

      <ErrorAlert error={failure} />
      <StatusMessage message={message} />

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Name</TableHead>
            <TableHead>Slug</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {(organizations.data ?? []).map((organization: OrganizationView) => (
            <TableRow key={organization.id}>
              <TableCell className="font-medium">{organization.name}</TableCell>
              <TableCell>{organization.slug}</TableCell>
              <TableCell>
                <div className="flex flex-nowrap gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      setSelected(organization)
                      setDraft({
                        name: organization.name,
                        slug: organization.slug,
                      })
                      setMessage(null)
                    }}
                  >
                    Inspect
                  </Button>
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => {
                        setMessage(null)
                        remove.mutate(organization.id)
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

      {selected ? (
        <Dialog open onOpenChange={(open) => !open && setSelected(null)}>
          <DialogContent className="max-w-2xl">
            <DialogHeader>
              <DialogTitle>{selected.name}</DialogTitle>
              <DialogDescription>
                Update the organization and manage its memberships.
              </DialogDescription>
            </DialogHeader>

            <div className="flex flex-col gap-4">
              {canUpdate ? (
                <form
                  className="flex flex-col gap-3"
                  onSubmit={(event) => {
                    event.preventDefault()
                    setMessage(null)
                    save.mutate({ id: selected.id, draft })
                  }}
                >
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="org-name">Name</Label>
                    <Input
                      id="org-name"
                      value={draft.name}
                      onChange={(event) =>
                        setDraft({ ...draft, name: event.target.value })
                      }
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="org-slug">Slug</Label>
                    <Input
                      id="org-slug"
                      value={draft.slug}
                      onChange={(event) =>
                        setDraft({ ...draft, slug: event.target.value })
                      }
                    />
                  </div>
                  <div>
                    <Button type="submit" disabled={save.isPending}>
                      {save.isPending ? "Saving" : "Save organization"}
                    </Button>
                  </div>
                </form>
              ) : null}

              <section className="flex flex-col gap-2">
                <h3 className="text-sm font-semibold">Members</h3>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>User</TableHead>
                      <TableHead>Role</TableHead>
                      <TableHead />
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {(members.data ?? []).map((member: MemberView) => (
                      <TableRow key={member.user_id}>
                        <TableCell className="text-xs">
                          {member.user_id}
                        </TableCell>
                        <TableCell>
                          <Badge variant="secondary">{member.role}</Badge>
                        </TableCell>
                        <TableCell>
                          <div className="flex flex-nowrap gap-2">
                            <Select
                              value={member.role}
                              onValueChange={(role) => {
                                setMessage(null)
                                changeMemberRole.mutate({
                                  organizationId: selected.id,
                                  userId: member.user_id,
                                  role,
                                })
                              }}
                            >
                              <SelectTrigger className="w-28" size="sm">
                                <SelectValue />
                              </SelectTrigger>
                              <SelectContent>
                                {MEMBER_ROLES.map((role) => (
                                  <SelectItem key={role} value={role}>
                                    {role}
                                  </SelectItem>
                                ))}
                              </SelectContent>
                            </Select>
                            <Button
                              variant="destructive"
                              size="sm"
                              disabled={removeMember.isPending}
                              onClick={() => {
                                setMessage(null)
                                removeMember.mutate({
                                  organizationId: selected.id,
                                  userId: member.user_id,
                                })
                              }}
                            >
                              Remove
                            </Button>
                          </div>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>

                <form
                  className="flex flex-wrap items-end gap-2"
                  onSubmit={(event) => {
                    event.preventDefault()
                    if (memberUserId !== "") {
                      setMessage(null)
                      addMember.mutate({
                        organizationId: selected.id,
                        userId: memberUserId,
                        role: memberRole,
                      })
                    }
                  }}
                >
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="org-member-user">Add member</Label>
                    <Select
                      value={memberUserId}
                      onValueChange={setMemberUserId}
                    >
                      <SelectTrigger id="org-member-user" className="w-56">
                        <SelectValue placeholder="Pick an account" />
                      </SelectTrigger>
                      <SelectContent>
                        {availableUsers.map((user) => (
                          <SelectItem key={user.id} value={user.id}>
                            {user.email}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="org-member-role">Role</Label>
                    <Select value={memberRole} onValueChange={setMemberRole}>
                      <SelectTrigger id="org-member-role" className="w-28">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {MEMBER_ROLES.map((role) => (
                          <SelectItem key={role} value={role}>
                            {role}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                  <Button
                    type="submit"
                    disabled={addMember.isPending || memberUserId === ""}
                  >
                    {addMember.isPending ? "Adding" : "Add"}
                  </Button>
                </form>
              </section>

              <section className="flex flex-col gap-2">
                <h3 className="text-sm font-semibold">Invitations</h3>
                {(invitations.data ?? []).length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    No pending invitations.
                  </p>
                ) : (
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Email</TableHead>
                        <TableHead>Role</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {(invitations.data ?? []).map((invitation) => (
                        <TableRow key={invitation.id}>
                          <TableCell>{invitation.email}</TableCell>
                          <TableCell>{invitation.role}</TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                )}
              </section>
            </div>

            <DialogFooter>
              <Button variant="outline" onClick={() => setSelected(null)}>
                Close
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </div>
  )
}
