import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createMediaGroup,
  deleteMediaGroup,
  type MediaGroupView,
  updateMediaGroup,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
import { tableColumns } from "@/features/admin/columns"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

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
    () =>
      tableColumns<MediaGroupView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
        },
        {
          id: "artwork",
          title: "Artwork",
          cell: (row) =>
            row.artwork ? (
              <img
                src={row.artwork}
                alt=""
                className="size-8 rounded-sm border object-cover"
              />
            ) : (
              <Badge variant="outline">automatic</Badge>
            ),
        },
        {
          id: "members",
          title: "Members",
          cell: (row) => row.member_count,
        },
      ]),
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
            <Field id="media-group-name" label="Name">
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
            </Field>
            <Field id="media-group-artwork" label="Artwork URL">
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
            </Field>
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
            getRowLabel={(group) => group.name}
            queryKey={["media", "groups"]}
            query={(request) =>
              fetchPage<MediaGroupView>("/api/v1/media-groups", request)
            }
            searchPlaceholder="Search groups…"
            filters={[
              { key: "name", label: "Name", type: "text" },
              { key: "artwork", label: "Artwork", type: "text" },
              { key: "member_count", label: "Members", type: "text" },
            ]}
            rowActions={(group) => {
              const actions: RowAction[] = [
                {
                  label: "Edit",
                  icon: Pencil,
                  onSelect: () =>
                    setEditor({
                      id: group.id,
                      draft: {
                        name: group.name,
                        artwork: group.artwork ?? "",
                      },
                    }),
                },
                {
                  label: "Delete",
                  icon: Trash2,
                  destructive: true,
                  onSelect: () => setDeleting(group),
                },
              ]
              return actions
            }}
            actions={[
              {
                label: "Add group",
                icon: Plus,
                onClick: () => setEditor({ id: null, draft: emptyDraft }),
              },
            ]}
          />
        )}

        <ConfirmDialog
          open={deleting !== null}
          onOpenChange={(open) => !open && setDeleting(null)}
          title="Delete media group"
          description={
            <>Delete {deleting?.name}? Members lose their artwork override.</>
          }
          confirmLabel="Delete"
          pending={removeGroup.isPending}
          onConfirm={() => {
            if (deleting) removeGroup.mutate(deleting.id)
          }}
        />
      </SheetContent>
    </Sheet>
  )
}
