import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createDistribution,
  createTemplate,
  type DistributionView,
  deleteDistribution,
  deleteTemplate,
  type MediaGroupView,
  type TemplateView,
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

type TemplateDraft = {
  name: string
  distribution: string
  version: string
  architecture: string
  format: string
  source: string
  mediaGroup: string
}

const emptyTemplateDraft: TemplateDraft = {
  name: "",
  distribution: "",
  version: "",
  architecture: "x86_64",
  format: "qcow2",
  source: "",
  mediaGroup: "",
}

type DistributionDraft = {
  name: string
  family: string
  version: string
  architecture: string
}

const emptyDistributionDraft: DistributionDraft = {
  name: "",
  family: "",
  version: "",
  architecture: "x86_64",
}

/// OS templates and their distributions, stacked without a page header.
export function AdminMediaTemplatesSections({
  groups,
}: {
  groups: MediaGroupView[]
}) {
  const queryClient = useQueryClient()
  const [templateDraft, setTemplateDraft] =
    useState<TemplateDraft>(emptyTemplateDraft)
  const [creatingTemplate, setCreatingTemplate] = useState(false)
  const [deletingTemplate, setDeletingTemplate] = useState<TemplateView | null>(
    null,
  )
  const [distDraft, setDistDraft] = useState<DistributionDraft>(
    emptyDistributionDraft,
  )
  const [creatingDistribution, setCreatingDistribution] = useState(false)
  const [deletingDistribution, setDeletingDistribution] =
    useState<DistributionView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["media", "templates"] })
    void queryClient.invalidateQueries({
      queryKey: ["media", "distributions"],
    })
  }

  const createTemplateAction = useMutation({
    mutationFn: async () => {
      await createTemplate({
        body: {
          name: templateDraft.name,
          distribution: templateDraft.distribution,
          version: templateDraft.version,
          architecture: templateDraft.architecture,
          format: templateDraft.format,
          source: templateDraft.source,
          source_kind: "url",
          media_group:
            templateDraft.mediaGroup === "" ? null : templateDraft.mediaGroup,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingTemplate(false)
      setTemplateDraft(emptyTemplateDraft)
      invalidate()
    },
  })

  const removeTemplate = useMutation({
    mutationFn: (id: string) =>
      deleteTemplate({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeletingTemplate(null)
      invalidate()
    },
  })

  const createDist = useMutation({
    mutationFn: async () => {
      await createDistribution({
        body: {
          name: distDraft.name,
          family: distDraft.family,
          version: distDraft.version,
          architecture: distDraft.architecture,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingDistribution(false)
      setDistDraft(emptyDistributionDraft)
      invalidate()
    },
  })

  const removeDistribution = useMutation({
    mutationFn: (id: string) =>
      deleteDistribution({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeletingDistribution(null)
      invalidate()
    },
  })

  const templateColumns = useMemo<ColumnDef<DataGridFeatures, TemplateView>[]>(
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
        id: "version",
        header: ({ column }) => (
          <DataGridColumnHeader title="Version" column={column} visibility />
        ),
        cell: ({ row }) => row.original.version,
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
        id: "format",
        header: ({ column }) => (
          <DataGridColumnHeader title="Format" column={column} visibility />
        ),
        cell: ({ row }) => row.original.format,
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
          <Badge variant={row.original.enabled ? "default" : "outline"}>
            {row.original.status}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [groups],
  )

  const distributionColumns = useMemo<
    ColumnDef<DataGridFeatures, DistributionView>[]
  >(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => row.original.name,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "family",
        id: "family",
        header: ({ column }) => (
          <DataGridColumnHeader title="Family" column={column} visibility />
        ),
        cell: ({ row }) => row.original.family,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "version",
        id: "version",
        header: ({ column }) => (
          <DataGridColumnHeader title="Version" column={column} visibility />
        ),
        cell: ({ row }) => row.original.version,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "architecture",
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
    ],
    [],
  )

  return (
    <>
      <ResourceTable
        title="OS Templates"
        description="OS templates used to create and rebuild servers."
        columns={templateColumns}
        getRowId={(template) => template.id}
        getRowLabel={(template) => template.name}
        queryKey={["media", "templates"]}
        query={(request) =>
          fetchPage<TemplateView>("/api/v1/templates", request)
        }
        searchPlaceholder="Search templates…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "distribution", label: "Distribution", type: "text" },
          { key: "version", label: "Version", type: "text" },
          { key: "architecture", label: "Architecture", type: "text" },
          { key: "format", label: "Format", type: "text" },
          { key: "media_group", label: "Media group", type: "text" },
          { key: "status", label: "Status", type: "text" },
        ]}
        rowActions={(template) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingTemplate(template),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add template",
            icon: Plus,
            onClick: () => {
              setTemplateDraft(emptyTemplateDraft)
              setCreatingTemplate(true)
            },
          },
        ]}
      />

      <ResourceTable
        title="Distributions"
        description="Distribution metadata attached to templates."
        columns={distributionColumns}
        getRowId={(distribution) => distribution.id}
        getRowLabel={(distribution) => distribution.name}
        queryKey={["media", "distributions"]}
        query={(request) =>
          fetchPage<DistributionView>("/api/v1/distributions", request)
        }
        searchPlaceholder="Search distributions…"
        rowActions={(distribution) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingDistribution(distribution),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add distribution",
            icon: Plus,
            onClick: () => {
              setDistDraft(emptyDistributionDraft)
              setCreatingDistribution(true)
            },
          },
        ]}
      />

      <FormSheet
        open={creatingTemplate}
        onOpenChange={setCreatingTemplate}
        title="Add template"
        description="Register an OS template."
        submitLabel="Add"
        pending={createTemplateAction.isPending}
        error={createTemplateAction.error}
        onSubmit={() => createTemplateAction.mutate()}
      >
        <TemplateFields
          idPrefix="template"
          draft={templateDraft}
          groups={groups}
          onChange={setTemplateDraft}
        />
      </FormSheet>

      <FormSheet
        open={creatingDistribution}
        onOpenChange={setCreatingDistribution}
        title="Add distribution"
        description="Attach distribution metadata to templates."
        submitLabel="Add"
        pending={createDist.isPending}
        error={createDist.error}
        onSubmit={() => createDist.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="dist-name">Name</Label>
          <Input
            id="dist-name"
            required
            value={distDraft.name}
            onChange={(event) =>
              setDistDraft({ ...distDraft, name: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="dist-family">Family</Label>
          <Input
            id="dist-family"
            required
            value={distDraft.family}
            onChange={(event) =>
              setDistDraft({ ...distDraft, family: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="dist-version">Version</Label>
          <Input
            id="dist-version"
            required
            value={distDraft.version}
            onChange={(event) =>
              setDistDraft({ ...distDraft, version: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="dist-architecture">Architecture</Label>
          <Input
            id="dist-architecture"
            required
            value={distDraft.architecture}
            onChange={(event) =>
              setDistDraft({ ...distDraft, architecture: event.target.value })
            }
          />
        </div>
      </FormSheet>

      <AlertDialog
        open={deletingTemplate !== null}
        onOpenChange={(open) => !open && setDeletingTemplate(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete template</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingTemplate?.name}? Servers built from it are
              unaffected.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeTemplate.isPending}
              onClick={() => {
                if (deletingTemplate) removeTemplate.mutate(deletingTemplate.id)
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingDistribution !== null}
        onOpenChange={(open) => !open && setDeletingDistribution(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete distribution</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingDistribution?.name}? Templates that reference it
              lose their artwork.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeDistribution.isPending}
              onClick={() => {
                if (deletingDistribution) {
                  removeDistribution.mutate(deletingDistribution.id)
                }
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

function TemplateFields({
  idPrefix,
  draft,
  groups,
  onChange,
}: {
  idPrefix: string
  draft: TemplateDraft
  groups: MediaGroupView[]
  onChange: (draft: TemplateDraft) => void
}) {
  return (
    <>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-name`}>Name</Label>
        <Input
          id={`${idPrefix}-name`}
          required
          value={draft.name}
          onChange={(event) => onChange({ ...draft, name: event.target.value })}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-distribution`}>Distribution</Label>
        <Input
          id={`${idPrefix}-distribution`}
          required
          value={draft.distribution}
          onChange={(event) =>
            onChange({ ...draft, distribution: event.target.value })
          }
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-version`}>Version</Label>
        <Input
          id={`${idPrefix}-version`}
          required
          value={draft.version}
          onChange={(event) =>
            onChange({ ...draft, version: event.target.value })
          }
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-architecture`}>Architecture</Label>
        <Input
          id={`${idPrefix}-architecture`}
          required
          value={draft.architecture}
          onChange={(event) =>
            onChange({ ...draft, architecture: event.target.value })
          }
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-format`}>Format</Label>
        <Input
          id={`${idPrefix}-format`}
          required
          value={draft.format}
          onChange={(event) =>
            onChange({ ...draft, format: event.target.value })
          }
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-source`}>Source</Label>
        <Input
          id={`${idPrefix}-source`}
          required
          value={draft.source}
          onChange={(event) =>
            onChange({ ...draft, source: event.target.value })
          }
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor={`${idPrefix}-media-group`}>Media group</Label>
        <SelectInput
          id={`${idPrefix}-media-group`}
          value={draft.mediaGroup}
          onChange={(value) => onChange({ ...draft, mediaGroup: value })}
        >
          <SelectOption value="">No media group</SelectOption>
          {groups.map((group) => (
            <SelectOption key={group.id} value={group.id}>
              {group.name}
            </SelectOption>
          ))}
        </SelectInput>
      </div>
    </>
  )
}
