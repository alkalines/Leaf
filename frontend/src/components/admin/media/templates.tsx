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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { OsArtwork } from "./os-artwork"

type TemplateDraft = {
  name: string
  distribution: string
  version: string
  architecture: string
  format: string
  kind: string
  source: string
  mediaGroup: string
}

const emptyTemplateDraft: TemplateDraft = {
  name: "",
  distribution: "",
  version: "",
  architecture: "x86_64",
  format: "qcow2",
  kind: "vm",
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
          kind: templateDraft.kind,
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
    () =>
      tableColumns<TemplateView>([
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
          id: "version",
          title: "Version",
          cell: (row) => row.version,
        },
        {
          id: "architecture",
          title: "Architecture",
          cell: (row) => row.architecture,
        },
        {
          id: "format",
          title: "Format",
          cell: (row) => row.format,
        },
        {
          id: "kind",
          title: "Kind",
          cell: (row) => row.kind,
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
          cell: (row) => (
            <StatusBadge tone={activeStatusTone(row.enabled)}>
              {row.status}
            </StatusBadge>
          ),
        },
      ]),
    [groups],
  )

  const distributionColumns = useMemo<
    ColumnDef<DataGridFeatures, DistributionView>[]
  >(
    () =>
      tableColumns<DistributionView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => row.name,
          primary: true,
          sorting: true,
        },
        {
          id: "family",
          accessorKey: "family",
          title: "Family",
          cell: (row) => row.family,
        },
        {
          id: "version",
          accessorKey: "version",
          title: "Version",
          cell: (row) => row.version,
        },
        {
          id: "architecture",
          accessorKey: "architecture",
          title: "Architecture",
          cell: (row) => row.architecture,
        },
      ]),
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
          { key: "kind", label: "Kind", type: "text" },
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
        <Field id="dist-name" label="Name">
          <Input
            id="dist-name"
            required
            value={distDraft.name}
            onChange={(event) =>
              setDistDraft({ ...distDraft, name: event.target.value })
            }
          />
        </Field>
        <Field id="dist-family" label="Family">
          <Input
            id="dist-family"
            required
            value={distDraft.family}
            onChange={(event) =>
              setDistDraft({ ...distDraft, family: event.target.value })
            }
          />
        </Field>
        <Field id="dist-version" label="Version">
          <Input
            id="dist-version"
            required
            value={distDraft.version}
            onChange={(event) =>
              setDistDraft({ ...distDraft, version: event.target.value })
            }
          />
        </Field>
        <Field id="dist-architecture" label="Architecture">
          <Input
            id="dist-architecture"
            required
            value={distDraft.architecture}
            onChange={(event) =>
              setDistDraft({ ...distDraft, architecture: event.target.value })
            }
          />
        </Field>
      </FormSheet>

      <ConfirmDialog
        open={deletingTemplate !== null}
        onOpenChange={(open) => !open && setDeletingTemplate(null)}
        title="Delete template"
        description={
          <>
            Delete {deletingTemplate?.name}? Servers built from it are
            unaffected.
          </>
        }
        confirmLabel="Delete"
        pending={removeTemplate.isPending}
        onConfirm={() => {
          if (deletingTemplate) removeTemplate.mutate(deletingTemplate.id)
        }}
      />

      <ConfirmDialog
        open={deletingDistribution !== null}
        onOpenChange={(open) => !open && setDeletingDistribution(null)}
        title="Delete distribution"
        description={
          <>
            Delete {deletingDistribution?.name}? Templates that reference it
            lose their artwork.
          </>
        }
        confirmLabel="Delete"
        pending={removeDistribution.isPending}
        onConfirm={() => {
          if (deletingDistribution) {
            removeDistribution.mutate(deletingDistribution.id)
          }
        }}
      />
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
      <Field id={`${idPrefix}-name`} label="Name">
        <Input
          id={`${idPrefix}-name`}
          required
          value={draft.name}
          onChange={(event) => onChange({ ...draft, name: event.target.value })}
        />
      </Field>
      <Field id={`${idPrefix}-distribution`} label="Distribution">
        <Input
          id={`${idPrefix}-distribution`}
          required
          value={draft.distribution}
          onChange={(event) =>
            onChange({ ...draft, distribution: event.target.value })
          }
        />
      </Field>
      <Field id={`${idPrefix}-version`} label="Version">
        <Input
          id={`${idPrefix}-version`}
          required
          value={draft.version}
          onChange={(event) =>
            onChange({ ...draft, version: event.target.value })
          }
        />
      </Field>
      <Field id={`${idPrefix}-architecture`} label="Architecture">
        <Input
          id={`${idPrefix}-architecture`}
          required
          value={draft.architecture}
          onChange={(event) =>
            onChange({ ...draft, architecture: event.target.value })
          }
        />
      </Field>
      <Field id={`${idPrefix}-format`} label="Format">
        <Input
          id={`${idPrefix}-format`}
          required
          value={draft.format}
          onChange={(event) =>
            onChange({ ...draft, format: event.target.value })
          }
        />
      </Field>
      <Field id={`${idPrefix}-kind`} label="Kind">
        <SelectInput
          id={`${idPrefix}-kind`}
          value={draft.kind}
          onChange={(kind) => onChange({ ...draft, kind })}
        >
          <SelectOption value="vm">VM</SelectOption>
          <SelectOption value="container">Container</SelectOption>
        </SelectInput>
      </Field>
      <Field id={`${idPrefix}-source`} label="Source">
        <Input
          id={`${idPrefix}-source`}
          required
          value={draft.source}
          onChange={(event) =>
            onChange({ ...draft, source: event.target.value })
          }
        />
      </Field>
      <Field id={`${idPrefix}-media-group`} label="Media group">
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
      </Field>
    </>
  )
}
