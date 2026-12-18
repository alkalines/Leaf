import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import {
  createMediaGroup,
  deleteMediaGroup,
  type MediaGroupView,
  updateMediaGroup,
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
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"

type GroupDraft = {
  name: string
  artwork: string
}

const emptyDraft: GroupDraft = { name: "", artwork: "" }

/// Sheet for creating, editing, and deleting media groups and their artwork
/// overrides. Mounted only while open so no requests run before it is opened.
export function MediaGroupsDialog({
  open,
  onOpenChange,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  if (!open) {
    return null
  }

  return <MediaGroupsSheetBody onOpenChange={onOpenChange} />
}

function MediaGroupsSheetBody({
  onOpenChange,
}: {
  onOpenChange: (open: boolean) => void
}) {
  const queryClient = useQueryClient()
  const [editor, setEditor] = useState<{
    id: string | null
    draft: GroupDraft
  } | null>(null)
  const [deleting, setDeleting] = useState<MediaGroupView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["media", "groups"] })
  }

  const saveGroup = useMutation({
    mutationFn: async () => {
      if (!editor) return
      const body = {
        name: editor.draft.name,
        artwork:
          editor.draft.artwork.trim() === ""
            ? null
            : editor.draft.artwork.trim(),
      }

      if (editor.id === null) {
        await createMediaGroup({ body, throwOnError: true })
      } else {
        await updateMediaGroup({
          path: { id: editor.id },
          body,
          throwOnError: true,
        })
      }
    },
    onSuccess: () => {
      setEditor(null)
      invalidate()
    },
  })

  const removeGroup = useMutation({
    mutationFn: (id: string) =>
      deleteMediaGroup({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeleting(null)
      invalidate()
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, MediaGroupView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "artwork",
        header: ({ column }) => (
          <DataGridColumnHeader title="Artwork" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.artwork ? (
            <img
              src={row.original.artwork}
              alt=""
              className="size-8 rounded-sm border object-cover"
            />
          ) : (
            <Badge variant="outline">automatic</Badge>
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "members",
        header: ({ column }) => (
          <DataGridColumnHeader title="Members" column={column} visibility />
        ),
        cell: ({ row }) => row.original.member_count,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.name}
            actions={[
              {
                label: "Edit",
                onSelect: () =>
                  setEditor({
                    id: row.original.id,
                    draft: {
                      name: row.original.name,
                      artwork: row.original.artwork ?? "",
                    },
                  }),
              },
              {
                label: "Delete",
                destructive: true,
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
    [],
  )

  return (
    <Sheet open onOpenChange={onOpenChange}>
      <SheetContent side="right" className="sm:max-w-2xl">
        <SheetHeader>
          <SheetTitle>
            {editor
              ? editor.id === null
                ? "Add group"
                : "Edit group"
              : "Media groups"}
          </SheetTitle>
          <SheetDescription>
            Group templates and ISOs for visibility and artwork overrides.
          </SheetDescription>
        </SheetHeader>

        {editor ? (
          <form
            className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto"
            onSubmit={(event) => {
              event.preventDefault()
              saveGroup.mutate()
            }}
          >
            <ErrorAlert error={saveGroup.error} />
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="media-group-name">Name</Label>
              <Input
                id="media-group-name"
                required
                value={editor.draft.name}
                onChange={(event) =>
                  setEditor({
                    ...editor,
                    draft: { ...editor.draft, name: event.target.value },
                  })
                }
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="media-group-artwork">Artwork URL</Label>
              <Input
                id="media-group-artwork"
                value={editor.draft.artwork}
                onChange={(event) =>
                  setEditor({
                    ...editor,
                    draft: { ...editor.draft, artwork: event.target.value },
                  })
                }
              />
            </div>
            <div className="mt-auto flex justify-end gap-2">
              <Button
                type="button"
                variant="outline"
                onClick={() => setEditor(null)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={saveGroup.isPending}>
                {saveGroup.isPending ? "Saving" : "Save group"}
              </Button>
            </div>
          </form>
        ) : (
          <ResourceTable
            title="Groups"
            columns={columns}
            getRowId={(group) => group.id}
            queryKey={["media", "groups"]}
            query={(request) =>
              fetchPage<MediaGroupView>("/api/v1/media-groups", request)
            }
            searchPlaceholder="Search groups…"
            actions={
              <Button
                size="sm"
                onClick={() => setEditor({ id: null, draft: emptyDraft })}
              >
                Add group
              </Button>
            }
          />
        )}

        <AlertDialog
          open={deleting !== null}
          onOpenChange={(open) => !open && setDeleting(null)}
        >
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Delete media group</AlertDialogTitle>
              <AlertDialogDescription>
                Delete {deleting?.name}? Members lose their artwork override.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                disabled={removeGroup.isPending}
                onClick={() => {
                  if (deleting) removeGroup.mutate(deleting.id)
                }}
              >
                Delete
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </SheetContent>
    </Sheet>
  )
}
