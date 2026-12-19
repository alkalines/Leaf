import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Eye, ShieldCheck, Trash2, UserPlus } from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  addOrganizationMember,
  adminDeleteOrganization,
  type InvitationView,
  type MemberView,
  type OrganizationView,
  removeOrganizationMember,
  type UserView,
  updateOrganization,
  updateOrganizationMember,
} from "@/client"
import { OrganizationLogo } from "@/components/auth/organization/organization-logo"
import { OrganizationSsoProviders } from "@/components/auth/sso/organization-sso-providers"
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
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasAnyPermission, hasPermission } from "./permissions"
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
  const canSso = account
    ? hasAnyPermission(account, ["sso list", "sso view"])
    : false
  const [selected, setSelected] = useState<OrganizationView | null>(null)
  const [draft, setDraft] = useState({ name: "", slug: "" })
  const [deleting, setDeleting] = useState<OrganizationView | null>(null)
  const [addingMember, setAddingMember] = useState(false)
  const [memberUserId, setMemberUserId] = useState("")
  const [memberRole, setMemberRole] = useState("member")

  const users = useQuery({
    queryKey: [...keys.users, "lookup"],
    queryFn: () =>
      fetchPage<UserView>("/api/v1/users", { page: 1, perPage: 100 }).then(
        (page) => page.data,
      ),
  })

  const members = useQuery({
    queryKey: [...adminKeys.organizationMembers(selected?.id ?? ""), "lookup"],
    enabled: selected !== null,
    queryFn: () =>
      fetchPage<MemberView>(
        `/api/v1/organizations/${selected?.id ?? ""}/members`,
        { page: 1, perPage: 100 },
      ),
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
      toast.success("Organization updated.")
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
      setDeleting(null)
      setSelected(null)
      toast.success("Organization deleted.")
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
      setAddingMember(false)
      toast.success("Member added.")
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
      toast.success("Member role updated.")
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
      toast.success("Member removed.")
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
      !(members.data?.data ?? []).some(
        (member: MemberView) => member.user_id === user.id,
      ),
  )

  const organizationColumns = useMemo<
    ColumnDef<DataGridFeatures, OrganizationView>[]
  >(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex items-center gap-2.5">
            <OrganizationLogo organization={row.original} />
            <span className="font-medium">{row.original.name}</span>
          </div>
        ),
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "slug",
        id: "slug",
        header: ({ column }) => (
          <DataGridColumnHeader title="Slug" column={column} visibility />
        ),
        cell: ({ row }) => row.original.slug,
        enableSorting: true,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const memberColumns = useMemo<ColumnDef<DataGridFeatures, MemberView>[]>(
    () => [
      {
        id: "user",
        header: ({ column }) => (
          <DataGridColumnHeader title="User" column={column} visibility />
        ),
        cell: ({ row }) => {
          const memberUser = (users.data ?? []).find(
            (user) => user.id === row.original.user_id,
          )

          return (
            <div className="flex items-center gap-2.5">
              <UserAvatar
                user={memberUser ?? { email: row.original.user_id }}
                className="size-7"
              />
              <div className="min-w-0">
                <p className="truncate font-medium">
                  {memberUser?.email ?? row.original.user_id}
                </p>
                {memberUser?.username ? (
                  <p className="truncate text-xs text-muted-foreground">
                    {memberUser.username}
                  </p>
                ) : null}
              </div>
            </div>
          )
        },
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "role",
        header: ({ column }) => (
          <DataGridColumnHeader title="Role" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant="secondary">{row.original.role}</Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [users.data],
  )

  const invitationColumns = useMemo<
    ColumnDef<DataGridFeatures, InvitationView>[]
  >(
    () => [
      {
        accessorKey: "email",
        id: "email",
        header: ({ column }) => (
          <DataGridColumnHeader title="Email" column={column} visibility />
        ),
        cell: ({ row }) => row.original.email,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "role",
        id: "role",
        header: ({ column }) => (
          <DataGridColumnHeader title="Role" column={column} visibility />
        ),
        cell: ({ row }) => row.original.role,
        enableSorting: true,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Organizations"
        description="Inspect organizations, their members, invitations, and SSO providers."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Organization directory"
        description="Every organization in the installation."
        columns={organizationColumns}
        getRowId={(organization) => organization.id}
        getRowLabel={(organization) => organization.name}
        queryKey={adminKeys.organizations}
        query={(request) =>
          fetchPage<OrganizationView>("/api/v1/admin/organizations", request)
        }
        searchPlaceholder="Search organizations…"
        rowActions={(organization) => {
          const actions: RowAction[] = [
            {
              label: "Inspect",
              icon: Eye,
              onSelect: () => {
                setSelected(organization)
                setDraft({
                  name: organization.name,
                  slug: organization.slug,
                })
              },
            },
          ]
          if (canDelete) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(organization),
            })
          }
          return actions
        }}
      />

      {selected ? (
        <Sheet
          open
          onOpenChange={(open) => {
            if (!open) setSelected(null)
          }}
        >
          <SheetContent side="right" className="sm:max-w-2xl">
            <SheetHeader>
              <SheetTitle>{selected.name}</SheetTitle>
              <SheetDescription>
                Update the organization and manage its memberships, invitations,
                and SSO providers.
              </SheetDescription>
            </SheetHeader>

            <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto">
              {canUpdate ? (
                <form
                  className="flex flex-col gap-3"
                  onSubmit={(event) => {
                    event.preventDefault()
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

              <ResourceTable
                title="Members"
                description="Accounts with access to this organization."
                columns={memberColumns}
                getRowId={(member) => member.user_id}
                getRowLabel={(member) => member.user_id}
                queryKey={adminKeys.organizationMembers(selected.id)}
                query={(request) =>
                  fetchPage<MemberView>(
                    `/api/v1/organizations/${selected.id}/members`,
                    request,
                  )
                }
                searchPlaceholder="Search members…"
                filters={[
                  { key: "user_id", label: "User", type: "text" },
                  { key: "role", label: "Role", type: "text" },
                ]}
                rowActions={(member) => [
                  ...MEMBER_ROLES.filter((role) => role !== member.role).map(
                    (role) => ({
                      label: `Make ${role}`,
                      icon: ShieldCheck,
                      disabled: changeMemberRole.isPending,
                      onSelect: () => {
                        changeMemberRole.mutate({
                          organizationId: selected.id,
                          userId: member.user_id,
                          role,
                        })
                      },
                    }),
                  ),
                  {
                    label: "Remove",
                    icon: Trash2,
                    destructive: true,
                    disabled: removeMember.isPending,
                    onSelect: () => {
                      removeMember.mutate({
                        organizationId: selected.id,
                        userId: member.user_id,
                      })
                    },
                  },
                ]}
                actions={[
                  {
                    label: "Add member",
                    icon: UserPlus,
                    onClick: () => {
                      setMemberUserId("")
                      setAddingMember(true)
                    },
                  },
                ]}
              />

              <ResourceTable
                title="Pending invitations"
                description="Invitations waiting to be accepted."
                columns={invitationColumns}
                getRowId={(invitation) => invitation.id}
                queryKey={adminKeys.organizationInvitations(selected.id)}
                query={(request) =>
                  fetchPage<InvitationView>(
                    `/api/v1/organizations/${selected.id}/invitations`,
                    request,
                  )
                }
                searchPlaceholder="Search invitations…"
                showRowActions={false}
              />

              {canSso ? (
                <OrganizationSsoProviders
                  organizationId={selected.id}
                  organizationSlug={selected.slug}
                />
              ) : null}
            </div>
          </SheetContent>
        </Sheet>
      ) : null}
      {selected ? (
        <FormSheet
          open={addingMember}
          onOpenChange={setAddingMember}
          title="Add member"
          description={`Add an account to ${selected.name}.`}
          submitLabel="Add"
          pending={addMember.isPending}
          error={addMember.error}
          onSubmit={() => {
            if (memberUserId !== "") {
              addMember.mutate({
                organizationId: selected.id,
                userId: memberUserId,
                role: memberRole,
              })
            }
          }}
        >
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="org-member-user">Account</Label>
            <Select value={memberUserId} onValueChange={setMemberUserId}>
              <SelectTrigger id="org-member-user" className="w-full">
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
              <SelectTrigger id="org-member-role" className="w-full">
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
        </FormSheet>
      ) : null}

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete organization</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? This cannot be undone.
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
