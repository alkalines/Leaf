import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createNotice,
  deleteNotice,
  listUsers,
  type NoticeView,
  updateNotice,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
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
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { keys, toApiError } from "@/lib/api"

const noticesKey = ["platform", "notices"] as const

type NoticeDraft = {
  title: string
  body: string
  audience: string
  users: string[]
}

const emptyDraft: NoticeDraft = {
  title: "",
  body: "",
  audience: "all",
  users: [],
}

/// User notices shown in the panel.
export function NoticesSettings() {
  const queryClient = useQueryClient()
  const [open, setOpen] = useState(false)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [draft, setDraft] = useState<NoticeDraft>(emptyDraft)
  const [deleting, setDeleting] = useState<NoticeView | null>(null)

  const users = useQuery({
    queryKey: keys.users,
    enabled: open && draft.audience === "users",
    queryFn: async () => {
      try {
        const { data } = await listUsers({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  function closeSheet() {
    setOpen(false)
    setEditingId(null)
    setDraft(emptyDraft)
  }

  const save = useMutation({
    mutationFn: async () => {
      const body = {
        title: draft.title,
        body: draft.body,
        audience: draft.audience,
        users: draft.audience === "users" ? draft.users : [],
      }
      if (editingId === null) {
        await createNotice({ body, throwOnError: true })
      } else {
        await updateNotice({
          path: { id: editingId },
          body,
          throwOnError: true,
        })
      }
    },
    onSuccess: () => {
      closeSheet()
      void queryClient.invalidateQueries({ queryKey: noticesKey })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await deleteNotice({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeleting(null)
      void queryClient.invalidateQueries({ queryKey: noticesKey })
    },
  })

  const failure = save.error ?? remove.error

  function toggleUser(id: string) {
    setDraft((current) => ({
      ...current,
      users: current.users.includes(id)
        ? current.users.filter((userId) => userId !== id)
        : [...current.users, id],
    }))
  }

  const columns = useMemo<ColumnDef<DataGridFeatures, NoticeView>[]>(
    () => [
      {
        accessorKey: "title",
        id: "title",
        header: ({ column }) => (
          <DataGridColumnHeader title="Title" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.title}</span>
        ),
        minSize: 180,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "body",
        header: ({ column }) => (
          <DataGridColumnHeader title="Body" column={column} visibility />
        ),
        cell: ({ row }) => row.original.body,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "audience",
        header: ({ column }) => (
          <DataGridColumnHeader title="Audience" column={column} visibility />
        ),
        cell: ({ row }) => row.original.audience,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "active",
        header: ({ column }) => (
          <DataGridColumnHeader title="Active" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={row.original.active ? "default" : "outline"}>
            {row.original.active ? "yes" : "no"}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Notices"
        description="Notices shown in the panel."
        columns={columns}
        getRowId={(notice) => notice.id}
        getRowLabel={(notice) => notice.title}
        queryKey={noticesKey}
        query={(request) => fetchPage<NoticeView>("/api/v1/notices", request)}
        searchPlaceholder="Search notices…"
        rowActions={(notice) => {
          const actions: RowAction[] = [
            {
              label: "Edit",
              icon: Pencil,
              onSelect: () => {
                setEditingId(notice.id)
                setDraft({
                  title: notice.title,
                  body: notice.body,
                  audience: notice.audience,
                  users: notice.users,
                })
                setOpen(true)
              },
            },
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: remove.isPending,
              onSelect: () => setDeleting(notice),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add notice",
            icon: Plus,
            onClick: () => {
              setEditingId(null)
              setDraft(emptyDraft)
              setOpen(true)
            },
          },
        ]}
      />

      <FormSheet
        open={open}
        onOpenChange={(next) => {
          if (!next) closeSheet()
        }}
        title={editingId === null ? "Add notice" : "Edit notice"}
        description="Publish a notice to panel users."
        submitLabel={editingId === null ? "Create notice" : "Save notice"}
        pending={save.isPending}
        error={save.error ?? users.error}
        onSubmit={() => save.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="notice-title">Title</Label>
          <Input
            id="notice-title"
            required
            value={draft.title}
            onChange={(event) =>
              setDraft({ ...draft, title: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="notice-body">Body</Label>
          <Input
            id="notice-body"
            required
            value={draft.body}
            onChange={(event) =>
              setDraft({ ...draft, body: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="notice-audience">Audience</Label>
          <SelectInput
            id="notice-audience"
            value={draft.audience}
            onChange={(audience) => setDraft({ ...draft, audience })}
          >
            <SelectOption value="all">All users</SelectOption>
            <SelectOption value="admins">Administrators</SelectOption>
            <SelectOption value="users">Selected users</SelectOption>
          </SelectInput>
        </div>
        {draft.audience === "users" ? (
          <div className="flex flex-col gap-1.5">
            <Label>Users</Label>
            <div className="max-h-40 overflow-y-auto rounded-lg border p-2">
              {(users.data ?? []).map((user) => (
                <label
                  key={user.id}
                  htmlFor={`notice-user-${user.id}`}
                  className="flex items-center gap-2 text-sm"
                >
                  <Checkbox
                    id={`notice-user-${user.id}`}
                    checked={draft.users.includes(user.id)}
                    onCheckedChange={() => toggleUser(user.id)}
                  />
                  {user.email}
                </label>
              ))}
            </div>
          </div>
        ) : null}
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(next) => !next && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete notice</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.title}? It will no longer be shown to users.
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
