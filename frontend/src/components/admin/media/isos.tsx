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
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { SelectInput, SelectOption } from "@/features/admin/kit"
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
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex items-center gap-2">
            <OsArtwork
              distribution={row.original.distribution}
              mediaGroupArtwork={
                groups.find((group) => group.id === row.original.media_group)
                  ?.artwork
              }
            />
            <span className="font-medium">{row.original.name}</span>
          </div>
        ),
        minSize: 180,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "distribution",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Distribution"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.distribution,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "architecture",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Architecture"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.architecture,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "media-group",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Media group"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) =>
          groups.find((group) => group.id === row.original.media_group)?.name ??
          "—",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant="outline">{row.original.status}</Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="iso-name">Name</Label>
          <Input
            id="iso-name"
            required
            value={draft.name}
            onChange={(event) =>
              setDraft({ ...draft, name: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="iso-distribution">Distribution</Label>
          <Input
            id="iso-distribution"
            required
            value={draft.distribution}
            onChange={(event) =>
              setDraft({ ...draft, distribution: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="iso-architecture">Architecture</Label>
          <Input
            id="iso-architecture"
            required
            value={draft.architecture}
            onChange={(event) =>
              setDraft({ ...draft, architecture: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="iso-source">Source</Label>
          <Input
            id="iso-source"
            required
            value={draft.source}
            onChange={(event) =>
              setDraft({ ...draft, source: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="iso-media-group">Media group</Label>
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
        </div>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete ISO</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Servers that booted from it keep their
              disks.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeIso.isPending}
              onClick={() => {
                if (deleting) removeIso.mutate(deleting.id)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
