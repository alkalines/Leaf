import { useMutation, useQueryClient } from "@tanstack/react-query"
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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useQueryData,
} from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { keys } from "@/lib/api"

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

  const users = useQueryData(
    keys.users,
    async () => {
      const { data } = await listUsers({ throwOnError: true })
      return data?.data ?? []
    },
    { enabled: open && draft.audience === "users" },
  )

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
    () =>
      tableColumns<NoticeView>([
        {
          id: "title",
          accessorKey: "title",
          title: "Title",
          cell: (row) => <span className="font-medium">{row.title}</span>,
          primary: true,
          sorting: true,
          minSize: 180,
        },
        {
          id: "body",
          title: "Body",
          cell: (row) => row.body,
        },
        {
          id: "audience",
          title: "Audience",
          cell: (row) => row.audience,
        },
        {
          id: "active",
          title: "Active",
          cell: (row) => (
            <StatusBadge tone={activeStatusTone(row.active)}>
              {row.active ? "yes" : "no"}
            </StatusBadge>
          ),
        },
      ]),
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
        <Field id="notice-title" label="Title">
          <Input
            id="notice-title"
            required
            value={draft.title}
            onChange={(event) =>
              setDraft({ ...draft, title: event.target.value })
            }
          />
        </Field>
        <Field id="notice-body" label="Body">
          <Input
            id="notice-body"
            required
            value={draft.body}
            onChange={(event) =>
              setDraft({ ...draft, body: event.target.value })
            }
          />
        </Field>
        <Field id="notice-audience" label="Audience">
          <SelectInput
            id="notice-audience"
            value={draft.audience}
            onChange={(audience) => setDraft({ ...draft, audience })}
          >
            <SelectOption value="all">All users</SelectOption>
            <SelectOption value="admins">Administrators</SelectOption>
            <SelectOption value="users">Selected users</SelectOption>
          </SelectInput>
        </Field>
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

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(next) => !next && setDeleting(null)}
        title="Delete notice"
        description={
          <>Delete {deleting?.title}? It will no longer be shown to users.</>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) remove.mutate(deleting.id)
        }}
      />
    </div>
  )
}
