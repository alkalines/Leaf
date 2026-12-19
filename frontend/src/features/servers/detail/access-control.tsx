import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Building2, Pencil, Trash2, User, UserPlus } from "lucide-react"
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
import { useServerAccess } from "@/features/servers/access"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { useOrganizations } from "@/features/settings/hooks"
import { toApiError } from "@/lib/api"

const DEFAULT_PERMISSIONS = [
  "websocket.connect",
  "control.start",
  "control.stop",
  "control.restart",
]

type AccessRow = {
  id: string
  label: string
  type: "user" | "org"
  root: boolean
  subuser: SubuserView | null
}

/// Per-server access management for the owner, user subusers, and organizations.
export function AccessControlPanel({ server }: { server: ServerView }) {
  const queryClient = useQueryClient()
  const access = useServerAccess()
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

  const rows = useMemo<AccessRow[]>(() => {
    const next: AccessRow[] = [
      ownerIsOrganization
        ? {
            id: `root-${ownerId}`,
            label: organizationName,
            type: "org",
            root: true,
            subuser: null,
          }
        : {
            id: `root-${server.owner_id}`,
            label: userOwnerLabel,
            type: "user",
            root: true,
            subuser: null,
          },
    ]

    for (const subuser of subusers.data ?? []) {
      next.push({
        id: subuser.user_id,
        label: subuser.email,
        type: "user",
        root: false,
        subuser,
      })
    }

    return next
  }, [
    ownerIsOrganization,
    ownerId,
    organizationName,
    server.owner_id,
    userOwnerLabel,
    subusers.data,
  ])

  const columns = useMemo<ColumnDef<DataGridFeatures, AccessRow>[]>(
    () => [
      {
        id: "account",
        header: "Account",
        cell: ({ row }) => (
          <span className="font-medium">{row.original.label}</span>
        ),
      },
      {
        id: "type",
        header: "Type",
        cell: ({ row }) => {
          const isOrganization = row.original.type === "org"
          const Icon = isOrganization ? Building2 : User

          return (
            <Badge variant="outline">
              <Icon />
              {isOrganization ? "Org" : "User"}
            </Badge>
          )
        },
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
        title="Accounts"
        description="Users and organizations with access to this server."
        columns={columns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.label}
        queryKey={[
          "server",
          server.id,
          "subusers",
          "table",
          rows.map((row) => row.id).join(","),
        ]}
        query={async (request) => localPage(rows, request, (row) => row.label)}
        filters={[
          { key: "label", label: "Account", type: "text" },
          {
            key: "type",
            label: "Type",
            type: "select",
            options: [
              { value: "user", label: "User" },
              { value: "org", label: "Org" },
            ],
          },
          { key: "root", label: "Root", type: "boolean" },
          { key: "subuser.permissions", label: "Permissions", type: "text" },
        ]}
        rowActions={(row) => {
          const subuser = row.subuser
          if (!subuser || !access.fullAccess) {
            return []
          }
          const actions: RowAction[] = [
            {
              label: "Edit permissions",
              icon: Pencil,
              onSelect: () => {
                setEditing(subuser)
                setEditPermissions(subuser.permissions)
              },
            },
            {
              label: "Remove",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(subuser),
            },
          ]
          return actions
        }}
        actions={
          access.fullAccess
            ? [
                {
                  label: "Add subuser",
                  icon: UserPlus,
                  onClick: () => {
                    setNewEmail("")
                    setNewPermissions(DEFAULT_PERMISSIONS)
                    setAdding(true)
                  },
                },
              ]
            : []
        }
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
