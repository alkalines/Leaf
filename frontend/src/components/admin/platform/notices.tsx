import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import { createNotice, deleteNotice, type NoticeView } from "@/client"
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
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchArrayPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"

const noticesKey = ["platform", "notices"] as const

type NoticeDraft = {
  title: string
  body: string
}

const emptyDraft: NoticeDraft = {
  title: "",
  body: "",
}

/// User notices shown in the panel.
export function NoticesSettings() {
  const queryClient = useQueryClient()
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<NoticeDraft>(emptyDraft)
  const [deleting, setDeleting] = useState<NoticeView | null>(null)

  const create = useMutation({
    mutationFn: async () => {
      await createNotice({
        body: { title: draft.title, body: draft.body, audience: "all" },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setDraft(emptyDraft)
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

  const failure = create.error ?? remove.error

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
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.title}
            actions={[
              {
                label: "Delete",
                destructive: true,
                disabled: remove.isPending,
                onSelect: () => setDeleting(row.original),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [remove.isPending],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Notices"
        description="Notices shown in the panel."
        columns={columns}
        getRowId={(notice) => notice.id}
        queryKey={noticesKey}
        query={(request) =>
          fetchArrayPage<NoticeView>(
            "/api/v1/notices",
            request,
            (notice) => `${notice.title} ${notice.body}`,
          )
        }
        searchPlaceholder="Search notices…"
        actions={
          <Button
            onClick={() => {
              setDraft(emptyDraft)
              setCreating(true)
            }}
          >
            Add notice
          </Button>
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add notice"
        description="Publish a notice to panel users."
        submitLabel="Create notice"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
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
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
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
