import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import { toast } from "sonner"
import {
  addOrganizationMember,
  adminDeleteOrganization,
  adminListOrganizations,
  type InvitationView,
  listOrganizationInvitations,
  listOrganizationMembers,
  listUsers,
  type MemberView,
  type OrganizationView,
  removeOrganizationMember,
  updateOrganization,
  updateOrganizationMember,
} from "@/client"
import { OrganizationLogo } from "@/components/auth/organization/organization-logo"
import { UserAvatar } from "@/components/auth/user/user-avatar"
import { DataGridCard } from "@/components/data-grid"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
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
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"

const MEMBER_ROLES = ["owner", "admin", "member"] as const

export function AdminOrganizationsScreen() {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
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
      toast.success(t("admin.organizations.updated"))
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
      toast.success(t("admin.organizations.deleted"))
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
      toast.success(t("admin.organizations.memberAdded"))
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
      toast.success(t("admin.organizations.memberRoleUpdated"))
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
      toast.success(t("admin.organizations.memberRemoved"))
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

  const organizationColumns: ColumnDef<DataGridFeatures, OrganizationView>[] = [
    {
      accessorKey: "name",
      id: "name",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.name")}
          column={column}
          visibility
        />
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
        <DataGridColumnHeader
          title={t("common.slug")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => row.original.slug,
      enableSorting: true,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "actions",
      header: () => null,
      cell: ({ row }) => (
        <div className="flex flex-nowrap gap-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setSelected(row.original)
              setDraft({
                name: row.original.name,
                slug: row.original.slug,
              })
            }}
          >
            {t("common.inspect")}
          </Button>
          {canDelete ? (
            <Button
              variant="destructive"
              size="sm"
              disabled={remove.isPending}
              onClick={() => {
                remove.mutate(row.original.id)
              }}
            >
              {t("common.delete")}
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

  const memberColumns: ColumnDef<DataGridFeatures, MemberView>[] = [
    {
      id: "user",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.user")}
          column={column}
          visibility
        />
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
        <DataGridColumnHeader
          title={t("common.role")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => <Badge variant="secondary">{row.original.role}</Badge>,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "actions",
      header: () => null,
      cell: ({ row }) => (
        <div className="flex flex-nowrap gap-2">
          <Select
            value={row.original.role}
            onValueChange={(role) => {
              if (!selected) return
              changeMemberRole.mutate({
                organizationId: selected.id,
                userId: row.original.user_id,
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
              if (!selected) return
              removeMember.mutate({
                organizationId: selected.id,
                userId: row.original.user_id,
              })
            }}
          >
            {t("common.remove")}
          </Button>
        </div>
      ),
      size: 200,
      enableSorting: false,
      enableHiding: false,
      enableResizing: false,
    },
  ]

  const invitationColumns: ColumnDef<DataGridFeatures, InvitationView>[] = [
    {
      accessorKey: "email",
      id: "email",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.email")}
          column={column}
          visibility
        />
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
        <DataGridColumnHeader
          title={t("common.role")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => row.original.role,
      enableSorting: true,
      enableHiding: true,
      enableResizing: false,
    },
  ]

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.organizations.title")}
        description={t("admin.organizations.description")}
      />

      <ErrorAlert error={failure} />

      <DataGridCard
        title={t("admin.organizations.directory")}
        description={t("admin.organizations.directoryDesc")}
        columns={organizationColumns}
        data={organizations.data ?? []}
        getRowId={(organization) => organization.id}
      />

      {selected ? (
        <Dialog open onOpenChange={(open) => !open && setSelected(null)}>
          <DialogContent className="max-w-2xl">
            <DialogHeader>
              <DialogTitle>{selected.name}</DialogTitle>
              <DialogDescription>
                {t("admin.organizations.dialogDesc")}
              </DialogDescription>
            </DialogHeader>

            <div className="flex flex-col gap-4">
              {canUpdate ? (
                <form
                  className="flex flex-col gap-3"
                  onSubmit={(event) => {
                    event.preventDefault()
                    save.mutate({ id: selected.id, draft })
                  }}
                >
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="org-name">{t("common.name")}</Label>
                    <Input
                      id="org-name"
                      value={draft.name}
                      onChange={(event) =>
                        setDraft({ ...draft, name: event.target.value })
                      }
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="org-slug">{t("common.slug")}</Label>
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
                      {save.isPending
                        ? t("common.saving")
                        : t("admin.organizations.save")}
                    </Button>
                  </div>
                </form>
              ) : null}

              <section className="flex flex-col gap-2">
                <h3 className="text-sm font-semibold">
                  {t("admin.organizations.members")}
                </h3>
                <DataGridCard
                  title={t("admin.organizations.members")}
                  description={t("admin.organizations.membersDesc")}
                  columns={memberColumns}
                  data={members.data ?? []}
                  getRowId={(member) => member.user_id}
                />

                <form
                  className="flex flex-wrap items-end gap-2"
                  onSubmit={(event) => {
                    event.preventDefault()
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
                    <Label htmlFor="org-member-user">
                      {t("admin.organizations.addMember")}
                    </Label>
                    <Select
                      value={memberUserId}
                      onValueChange={setMemberUserId}
                    >
                      <SelectTrigger id="org-member-user" className="w-56">
                        <SelectValue
                          placeholder={t("admin.organizations.pickAccount")}
                        />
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
                    <Label htmlFor="org-member-role">{t("common.role")}</Label>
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
                    {addMember.isPending
                      ? t("admin.organizations.adding")
                      : t("admin.organizations.add")}
                  </Button>
                </form>
              </section>

              <section className="flex flex-col gap-2">
                <h3 className="text-sm font-semibold">
                  {t("admin.organizations.invitations")}
                </h3>
                {(invitations.data ?? []).length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t("admin.organizations.noPending")}
                  </p>
                ) : (
                  <DataGridCard
                    title={t("admin.organizations.pendingInvitations")}
                    description={t(
                      "admin.organizations.pendingInvitationsDesc",
                    )}
                    columns={invitationColumns}
                    data={invitations.data ?? []}
                    getRowId={(invitation) => invitation.id}
                  />
                )}
              </section>
            </div>

            <DialogFooter>
              <Button variant="outline" onClick={() => setSelected(null)}>
                {t("common.close")}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </div>
  )
}
