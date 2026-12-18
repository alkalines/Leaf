import { useState } from "react"
import {
  createMediaGroup,
  deleteMediaGroup,
  listMediaGroups,
  updateMediaGroup,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

/// Dialog for creating, editing, and deleting media groups and their artwork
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

  return <MediaGroupsDialogBody onOpenChange={onOpenChange} />
}

function MediaGroupsDialogBody({
  onOpenChange,
}: {
  onOpenChange: (open: boolean) => void
}) {
  const groups = useList(["media", "groups"], async () => {
    const { data } = await listMediaGroups({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [["media", "groups"]]
  const [editingId, setEditingId] = useState<string | null>(null)
  const [name, setName] = useText()
  const [artwork, setArtwork] = useText()

  function resetForm() {
    setEditingId(null)
    setName("")
    setArtwork("")
  }

  const saveGroup = useAction(async () => {
    const body = {
      name,
      artwork: artwork.trim() === "" ? null : artwork.trim(),
    }

    if (editingId === null) {
      await createMediaGroup({ body, throwOnError: true })
    } else {
      await updateMediaGroup({
        path: { id: editingId },
        body,
        throwOnError: true,
      })
    }

    resetForm()
  }, invalidate)

  const removeGroup = useAction(
    (id: string) => deleteMediaGroup({ path: { id }, throwOnError: true }),
    invalidate,
  )

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>Media groups</DialogTitle>
          <DialogDescription>
            Group templates and ISOs for visibility and artwork overrides.
          </DialogDescription>
        </DialogHeader>

        <Section
          title="Groups"
          error={groups.error ?? saveGroup.error ?? removeGroup.error}
        >
          <ErrorAlert
            error={groups.error ?? saveGroup.error ?? removeGroup.error}
          />
          <FormRow
            submit={editingId === null ? "Add group" : "Save group"}
            pending={saveGroup.isPending}
            onSubmit={() => saveGroup.mutate(undefined)}
          >
            <Field
              id="media-group-name"
              label="Name"
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="media-group-artwork"
              label="Artwork URL"
              value={artwork}
              onChange={setArtwork}
            />
            {editingId === null ? null : (
              <Button type="button" variant="outline" onClick={resetForm}>
                Cancel edit
              </Button>
            )}
          </FormRow>
          <DataTable
            rows={groups.data ?? []}
            rowKey={(row) => row.id}
            columns={[
              { header: "Name", render: (row) => row.name },
              {
                header: "Artwork",
                render: (row) =>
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
              { header: "Members", render: (row) => row.member_count },
              {
                header: "",
                render: (row) => (
                  <div className="flex flex-nowrap gap-2">
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => {
                        setEditingId(row.id)
                        setName(row.name)
                        setArtwork(row.artwork ?? "")
                      }}
                    >
                      Edit
                    </Button>
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={removeGroup.isPending}
                      onClick={() => removeGroup.mutate(row.id)}
                    >
                      Delete
                    </Button>
                  </div>
                ),
              },
            ]}
          />
        </Section>
      </DialogContent>
    </Dialog>
  )
}
