import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  addSubuser,
  listServerPermissions,
  removeSubuser,
  type ServerView,
  type SubuserView,
  updateSubuser,
} from "@/client"
import {
  formatPermissionLabel,
  formatServerPermission,
  type PermissionGroup,
  PermissionList,
} from "@/components/interface/permission-list"
import { PageHeader } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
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
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  fetchAllPages,
  filterItems,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { useOrganizations } from "@/features/settings/hooks"
import { toApiError } from "@/lib/api"

const DEFAULT_PERMISSIONS = [
  "websocket.connect",
  "control.start",
  "control.stop",
  "control.restart",
]

type UserAccessRow = {
  id: string
  label: string
  root: boolean
  subuser: SubuserView | null
}

type OrganizationAccessRow = {
  id: string
  label: string
  permission: string
}

/// Per-server access management for the owner, user subusers, and organizations.
export function AccessControlPanel({ server }: { server: ServerView }) {
  const queryClient = useQueryClient()
  const session = useSession()
  const organizations = useOrganizations()
  const [adding, setAdding] = useState(false)
  const [newEmail, setNewEmail] = useState("")
  const [newPermissions, setNewPermissions] =
    useState<string[]>(DEFAULT_PERMISSIONS)
  const [editing, setEditing] = useState<SubuserView | null>(null)
  const [editPermissions, setEditPermissions] = useState<string[]>([])
  const [deleting, setDeleting] = useState<SubuserView | null>(null)

  const ownerIsOrganization = server.owner_type === "organization"
  const ownerId = server.organization_id ?? server.owner_id
  const account = session.data
  const userOwnerLabel =
    account && account.id === server.owner_id ? account.email : server.owner_id
  const organizationName =
    organizations.data?.find((organization) => organization.id === ownerId)
      ?.name ?? ownerId

  const catalog = useQuery({
    queryKey: ["server-permissions"],
    queryFn: async () => {
      try {
        const { data } = await listServerPermissions({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const subusers = useQuery({
    queryKey: ["server", server.id, "subusers"],
    queryFn: () =>
      fetchAllPages<SubuserView>(`/api/v1/servers/${server.id}/subusers`, {
        perPage: 100,
      }),
  })

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", server.id, "subusers"],
    })
  }

  const add = useMutation({
    mutationFn: async (input: { email: string; permissions: string[] }) => {
      await addSubuser({
        path: { id: server.id },
        body: input,
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setAdding(false)
      toast.success("Subuser added.")
      invalidate()
    },
  })

  const update = useMutation({
    mutationFn: async (input: { userId: string; permissions: string[] }) => {
      await updateSubuser({
        path: { id: server.id, user_id: input.userId },
        body: { permissions: input.permissions },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setEditing(null)
      toast.success("Permissions saved.")
      invalidate()
    },
  })

  const remove = useMutation({
    mutationFn: async (userId: string) => {
      await removeSubuser({
        path: { id: server.id, user_id: userId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDeleting(null)
      toast.success("Subuser removed.")
      invalidate()
    },
  })

  const groups = useMemo<PermissionGroup[]>(
    () =>
      (catalog.data?.groups ?? []).map((group) => ({
        id: group.area,
        label: formatPermissionLabel(group.area),
        permissions: group.permissions.map((permission) => ({
          value: permission,
          label: formatServerPermission(permission),
        })),
      })),
    [catalog.data],
  )

  const userRows = useMemo<UserAccessRow[]>(() => {
    const rows: UserAccessRow[] = []

    if (!ownerIsOrganization) {
      rows.push({
        id: `root-${server.owner_id}`,
        label: userOwnerLabel,
        root: true,
        subuser: null,
      })
    }

    for (const subuser of subusers.data ?? []) {
      rows.push({
        id: subuser.user_id,
        label: subuser.email,
        root: false,
        subuser,
      })
    }

    return rows
  }, [ownerIsOrganization, server.owner_id, userOwnerLabel, subusers.data])

  const organizationRows = useMemo<OrganizationAccessRow[]>(() => {
    if (!ownerIsOrganization) {
      return []
    }

    return [
      {
        id: `root-${ownerId}`,
        label: organizationName,
        permission: "root",
      },
    ]
  }, [ownerIsOrganization, ownerId, organizationName])

  const userColumns = useMemo<ColumnDef<DataGridFeatures, UserAccessRow>[]>(
    () => [
      {
        id: "account",
        header: "Account",
        cell: ({ row }) => (
          <span className="font-medium">{row.original.label}</span>
        ),
      },
      {
        id: "permissions",
        header: "Permissions",
        cell: ({ row }) => {
          if (row.original.root) {
            return <Badge variant="outline">root</Badge>
          }

          const count = row.original.subuser?.permissions.length ?? 0

          return `${count} ${count === 1 ? "permission" : "permissions"}`
        },
      },
    ],
    [],
  )

  const organizationColumns = useMemo<
    ColumnDef<DataGridFeatures, OrganizationAccessRow>[]
  >(
    () => [
      {
        id: "organization",
        header: "Organization",
        cell: ({ row }) => (
          <span className="font-medium">{row.original.label}</span>
        ),
      },
      {
        id: "permissions",
        header: "Permissions",
        cell: ({ row }) => (
          <Badge variant="outline">{row.original.permission}</Badge>
        ),
      },
    ],
    [],
  )

  const localPage = <T extends object>(
    items: T[],
    request: PageRequest,
    label: (item: T) => string,
  ) => {
    const filtered = filterItems(items, request.filter)
    const term = request.search?.trim().toLowerCase() ?? ""
    const matching =
      term === ""
        ? filtered
        : filtered.filter((item) => label(item).toLowerCase().includes(term))
    const start = (request.page - 1) * request.perPage

    return {
      data: matching.slice(start, start + request.perPage),
      meta: {
        page: request.page,
        per_page: request.perPage,
        total: matching.length,
      },
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Access Control"
        description="Accounts and organizations with access to this server."
      />
      {subusers.error || catalog.error ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(subusers.error ?? catalog.error)}
        </p>
      ) : null}
      <ResourceTable
        title="Users"
        description="The owner and accounts granted access to this server."
        columns={userColumns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.label}
        queryKey={[
          "server",
          server.id,
          "subusers",
          "table",
          userRows.map((row) => row.id).join(","),
        ]}
        query={async (request) =>
          localPage(userRows, request, (row) => row.label)
        }
        filters={[
          { key: "label", label: "Account", type: "text" },
          { key: "root", label: "Root", type: "text" },
          { key: "subuser.permissions", label: "Permissions", type: "text" },
        ]}
        rowActions={(row) => {
          const subuser = row.subuser
          if (!subuser) {
            return []
          }
          const actions: RowAction[] = [
            {
              label: "Edit permissions",
              onSelect: () => {
                setEditing(subuser)
                setEditPermissions(subuser.permissions)
              },
            },
            {
              label: "Remove",
              destructive: true,
              onSelect: () => setDeleting(subuser),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add subuser",
            onClick: () => {
              setNewEmail("")
              setNewPermissions(DEFAULT_PERMISSIONS)
              setAdding(true)
            },
          },
        ]}
      />

      <ResourceTable
        title="Organizations"
        description="The organization that owns this server."
        columns={organizationColumns}
        getRowId={(row) => row.id}
        queryKey={["server", server.id, "organizations", "table"]}
        query={async (request) =>
          localPage(organizationRows, request, (row) => row.label)
        }
        filters={[
          { key: "label", label: "Organization", type: "text" },
          { key: "permission", label: "Permissions", type: "text" },
        ]}
        showRowActions={false}
      />

      <FormSheet
        open={adding}
        onOpenChange={setAdding}
        title="Add subuser"
        description="Grant an account access to this server."
        submitLabel="Add"
        pending={add.isPending}
        error={add.error}
        onSubmit={() =>
          add.mutate({ email: newEmail, permissions: newPermissions })
        }
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="subuser-email">Email</Label>
          <Input
            id="subuser-email"
            type="email"
            required
            value={newEmail}
            onChange={(event) => setNewEmail(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label>Permissions</Label>
          {catalog.isPending ? (
            <p className="text-sm text-muted-foreground">
              Loading permissions…
            </p>
          ) : (
            <PermissionList
              idPrefix="new-subuser"
              groups={groups}
              selected={newPermissions}
              onChange={setNewPermissions}
            />
          )}
        </div>
      </FormSheet>

      <FormSheet
        open={editing !== null}
        onOpenChange={(open) => {
          if (!open) setEditing(null)
        }}
        title="Edit permissions"
        description={`Choose the permissions for ${editing?.email ?? "this account"}.`}
        submitLabel="Save"
        pending={update.isPending}
        error={update.error}
        onSubmit={() => {
          if (editing) {
            update.mutate({
              userId: editing.user_id,
              permissions: editPermissions,
            })
          }
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label>Permissions</Label>
          {catalog.isPending ? (
            <p className="text-sm text-muted-foreground">
              Loading permissions…
            </p>
          ) : (
            <PermissionList
              idPrefix="edit-subuser"
              groups={groups}
              selected={editPermissions}
              onChange={setEditPermissions}
            />
          )}
        </div>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove subuser</AlertDialogTitle>
            <AlertDialogDescription>
              Remove {deleting?.email}? They lose access to this server.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) remove.mutate(deleting.user_id)
              }}
            >
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
