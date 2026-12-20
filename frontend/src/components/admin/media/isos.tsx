import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createIso,
  deleteIso,
  type IsoView,
  type MediaGroupView,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Badge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { OsArtwork } from "./os-artwork"

type IsoDraft = {
  name: string
  distribution: string
  architecture: string
  source: string
  mediaGroup: string
}

const emptyIsoDraft: IsoDraft = {
  name: "",
  distribution: "",
  architecture: "x86_64",
  source: "",
  mediaGroup: "",
}

/// Installable ISO images, stacked without a page header.
export function AdminMediaIsosSections({
  groups,
}: {
  groups: MediaGroupView[]
}) {
  const queryClient = useQueryClient()
  const [draft, setDraft] = useState<IsoDraft>(emptyIsoDraft)
  const [creating, setCreating] = useState(false)
  const [deleting, setDeleting] = useState<IsoView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["media", "isos"] })
  }

  const createIsoAction = useMutation({
    mutationFn: async () => {
      await createIso({
        body: {
          name: draft.name,
          distribution: draft.distribution,
          architecture: draft.architecture,
          source: draft.source,
          source_kind: "url",
          media_group: draft.mediaGroup === "" ? null : draft.mediaGroup,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setDraft(emptyIsoDraft)
      invalidate()
    },
  })

  const removeIso = useMutation({
    mutationFn: (id: string) => deleteIso({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeleting(null)
      invalidate()
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, IsoView>[]>(
    () =>
      tableColumns<IsoView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => (
            <div className="flex items-center gap-2">
              <OsArtwork
                distribution={row.distribution}
                mediaGroupArtwork={
                  groups.find((group) => group.id === row.media_group)?.artwork
                }
              />
              <span className="font-medium">{row.name}</span>
            </div>
          ),
          primary: true,
          sorting: true,
          minSize: 180,
        },
        {
          id: "distribution",
          title: "Distribution",
          cell: (row) => row.distribution,
        },
        {
          id: "architecture",
          title: "Architecture",
          cell: (row) => row.architecture,
        },
        {
          id: "media-group",
          title: "Media group",
          cell: (row) =>
            groups.find((group) => group.id === row.media_group)?.name ?? "—",
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => <Badge variant="outline">{row.status}</Badge>,
        },
      ]),
    [groups],
  )

  return (
    <>
      <ResourceTable
        title="ISOs"
        description="Installable ISO images available to virtual machines."
        columns={columns}
        getRowId={(iso) => iso.id}
        getRowLabel={(iso) => iso.name}
        queryKey={["media", "isos"]}
        query={(request) => fetchPage<IsoView>("/api/v1/isos", request)}
        searchPlaceholder="Search ISOs…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "distribution", label: "Distribution", type: "text" },
          { key: "architecture", label: "Architecture", type: "text" },
          { key: "media_group", label: "Media group", type: "text" },
          { key: "status", label: "Status", type: "text" },
        ]}
        rowActions={(iso) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(iso),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add ISO",
            icon: Plus,
            onClick: () => {
              setDraft(emptyIsoDraft)
              setCreating(true)
            },
          },
        ]}
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add ISO"
        description="Register an ISO image."
        submitLabel="Add"
        pending={createIsoAction.isPending}
        error={createIsoAction.error}
        onSubmit={() => createIsoAction.mutate()}
      >
        <Field id="iso-name" label="Name">
          <Input
            id="iso-name"
            required
            value={draft.name}
            onChange={(event) =>
              setDraft({ ...draft, name: event.target.value })
            }
          />
        </Field>
        <Field id="iso-distribution" label="Distribution">
          <Input
            id="iso-distribution"
            required
            value={draft.distribution}
            onChange={(event) =>
              setDraft({ ...draft, distribution: event.target.value })
            }
          />
        </Field>
        <Field id="iso-architecture" label="Architecture">
          <Input
            id="iso-architecture"
            required
            value={draft.architecture}
            onChange={(event) =>
              setDraft({ ...draft, architecture: event.target.value })
            }
          />
        </Field>
        <Field id="iso-source" label="Source">
          <Input
            id="iso-source"
            required
            value={draft.source}
            onChange={(event) =>
              setDraft({ ...draft, source: event.target.value })
            }
          />
        </Field>
        <Field id="iso-media-group" label="Media group">
          <SelectInput
            id="iso-media-group"
            value={draft.mediaGroup}
            onChange={(value) => setDraft({ ...draft, mediaGroup: value })}
          >
            <SelectOption value="">No media group</SelectOption>
            {groups.map((group) => (
              <SelectOption key={group.id} value={group.id}>
                {group.name}
              </SelectOption>
            ))}
          </SelectInput>
        </Field>
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete ISO"
        description={
          <>
            Delete {deleting?.name}? Servers that booted from it keep their
            disks.
          </>
        }
        confirmLabel="Delete"
        pending={removeIso.isPending}
        onConfirm={() => {
          if (deleting) removeIso.mutate(deleting.id)
        }}
      />
    </>
  )
}
