import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Trash2 } from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import {
  createTemplate,
  deleteTemplate,
  listNodeOsImages,
  listPlacement,
  type MediaGroupView,
  type OsImageView,
  type PlacementView,
  type TemplateView,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import {
  Accordion,
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption, useList } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { OsArtwork } from "./os-artwork"

type TemplateSourceType = "" | "incus" | "url"
type TemplateDownloadMode = "dynamic" | "all_nodes"

type TemplateDraft = {
  sourceType: TemplateSourceType
  nodeId: string
  imageAlias: string
  name: string
  distribution: string
  version: string
  variant: string
  architecture: string
  format: string
  kind: string
  source: string
  mediaGroup: string
  downloadMode: TemplateDownloadMode
}

const emptyTemplateDraft: TemplateDraft = {
  sourceType: "",
  nodeId: "",
  imageAlias: "",
  name: "",
  distribution: "",
  version: "",
  variant: "",
  architecture: "x86_64",
  format: "qcow2",
  kind: "vm",
  source: "",
  mediaGroup: "",
  downloadMode: "dynamic",
}

const IMAGE_ARCHITECTURES: Record<string, string> = {
  amd64: "x86_64",
  arm64: "aarch64",
  x86: "x86",
}

function imageSupports(image: OsImageView): string {
  const supports: string[] = []
  if (image.vm) {
    supports.push("VM")
  }
  if (image.container) {
    supports.push("Container")
  }

  return supports.length > 0 ? supports.join(" · ") : "Unsupported"
}

function imageMatches(image: OsImageView, query: string): boolean {
  if (query === "") {
    return true
  }
  const haystack = [
    image.distribution,
    image.release,
    image.variant,
    image.architecture,
    image.alias,
    imageSupports(image),
  ]
    .join(" ")
    .toLowerCase()

  return haystack.includes(query)
}

/// Local templates and their creation sheet, stacked without a page header.
export function AdminMediaLocalTemplatesSection({
  groups,
}: {
  groups: MediaGroupView[]
}) {
  const queryClient = useQueryClient()
  const [draft, setDraft] = useState<TemplateDraft>(emptyTemplateDraft)
  const [creating, setCreating] = useState(false)
  const [pickerOpen, setPickerOpen] = useState(false)
  const [deleting, setDeleting] = useState<TemplateView | null>(null)

  const urlMode = draft.sourceType === "url"

  const placement = useList(
    ["nodes", "placement"],
    async () => {
      const { data } = await listPlacement({
        query: { per_page: 200 },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    pickerOpen,
  )
  const nodeOptions = placement.data ?? []

  useEffect(() => {
    if (!pickerOpen) {
      return
    }
    const available = placement.data ?? []
    if (available.length === 0) {
      if (draft.nodeId !== "") {
        setDraft((current) => ({ ...current, nodeId: "" }))
      }
      return
    }
    if (available.some((node) => node.id === draft.nodeId)) {
      return
    }
    const preferred =
      available.find((node) => node.status === "online") ?? available[0]
    if (preferred) {
      setDraft((current) => ({ ...current, nodeId: preferred.id }))
    }
  }, [draft.nodeId, pickerOpen, placement.data])

  const catalog = useList(
    ["media", "os-images", draft.nodeId],
    async () => {
      const { data } = await listNodeOsImages({
        path: { id: draft.nodeId },
        query: { per_page: 200 },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    pickerOpen && draft.nodeId !== "",
  )
  const images = catalog.data ?? []

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["media", "templates"] })
  }

  const createTemplateAction = useMutation({
    mutationFn: async () => {
      await createTemplate({
        body: {
          name: draft.name,
          distribution: draft.distribution,
          version: draft.version,
          variant: draft.variant,
          architecture: draft.architecture,
          format: draft.format,
          kind: draft.kind,
          source: draft.source,
          source_kind: draft.sourceType,
          download_mode: urlMode ? "all_nodes" : draft.downloadMode,
          media_group: draft.mediaGroup === "" ? null : draft.mediaGroup,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setPickerOpen(false)
      setDraft(emptyTemplateDraft)
      invalidate()
    },
  })

  const removeTemplate = useMutation({
    mutationFn: (id: string) =>
      deleteTemplate({ path: { id }, throwOnError: true }),
    onSuccess: () => {
      setDeleting(null)
      invalidate()
    },
  })

  const chooseSourceType = (sourceType: TemplateSourceType) => {
    setDraft({ ...emptyTemplateDraft, sourceType })
    setPickerOpen(sourceType === "incus")
  }

  const selectImage = (image: OsImageView) => {
    const kind = image.vm ? "vm" : "container"

    setDraft((current) => ({
      ...current,
      imageAlias: image.alias,
      architecture: IMAGE_ARCHITECTURES[image.architecture] ?? "x86_64",
      name: image.alias,
      distribution: image.distribution,
      version: image.release,
      variant: image.variant,
      kind,
      format: kind === "vm" ? "qcow2" : "tar",
      source: image.alias,
    }))
    setPickerOpen(false)
  }

  const columns = useMemo<ColumnDef<DataGridFeatures, TemplateView>[]>(
    () =>
      tableColumns<TemplateView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => (
            <div className="flex items-center gap-2">
              <OsArtwork distribution={row.distribution} />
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
          id: "release",
          title: "Release",
          cell: (row) => row.version,
        },
        {
          id: "variant",
          title: "Variant",
          cell: (row) => row.variant,
        },
        {
          id: "architecture",
          title: "Architecture",
          cell: (row) => row.architecture,
        },
        {
          id: "alias",
          title: "Alias",
          cell: (row) => row.alias || "—",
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
          id: "download_mode",
          title: "Download",
          cell: (row) =>
            row.download_mode === "dynamic" ? "Dynamic" : "All nodes",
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

  return (
    <>
      <ResourceTable
        title="Local templates"
        description="Local templates used to create and rebuild servers."
        columns={columns}
        getRowId={(template) => template.id}
        getRowLabel={(template) => template.name}
        queryKey={["media", "templates"]}
        query={(request) =>
          fetchPage<TemplateView>("/api/v1/templates", request)
        }
        searchPlaceholder="Search local templates…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "distribution", label: "Distribution", type: "text" },
          { key: "version", label: "Release", type: "text" },
          { key: "variant", label: "Variant", type: "text" },
          { key: "architecture", label: "Architecture", type: "text" },
          { key: "alias", label: "Alias", type: "text" },
          { key: "format", label: "Format", type: "text" },
          { key: "kind", label: "Kind", type: "text" },
          {
            key: "download_mode",
            label: "Download",
            type: "select",
            operators: ["eq"],
            options: [
              { value: "dynamic", label: "Dynamic" },
              { value: "all_nodes", label: "All nodes" },
            ],
          },
          { key: "media_group", label: "Media group", type: "text" },
          { key: "status", label: "Status", type: "text" },
        ]}
        rowActions={(template) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(template),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add local template",
            icon: Plus,
            onClick: () => {
              setDraft(emptyTemplateDraft)
              setPickerOpen(false)
              setCreating(true)
            },
          },
        ]}
      />

      <FormSheet
        open={creating}
        onOpenChange={(open) => {
          setCreating(open)
          if (!open) {
            setPickerOpen(false)
          }
        }}
        title="Add local template"
        description="Register a template from an Incus image or a URL."
        submitLabel="Add"
        pending={createTemplateAction.isPending}
        error={createTemplateAction.error}
        onSubmit={() => {
          if (draft.sourceType === "") {
            return
          }
          createTemplateAction.mutate()
        }}
      >
        <TemplateFields
          draft={draft}
          groups={groups}
          onChooseSourceType={chooseSourceType}
          onOpenPicker={() => setPickerOpen(true)}
          onChange={setDraft}
        />
      </FormSheet>

      <IncusImagePicker
        open={creating && pickerOpen}
        onOpenChange={setPickerOpen}
        nodes={nodeOptions}
        images={images}
        selectedNodeId={draft.nodeId}
        placementError={placement.error}
        catalogError={catalog.error}
        onSelectNode={(nodeId) =>
          setDraft((current) => ({
            ...current,
            nodeId,
            imageAlias: "",
            source: "",
            name: "",
            distribution: "",
            version: "",
            variant: "",
            architecture: "x86_64",
            format: "qcow2",
            kind: "vm",
          }))
        }
        onSelect={selectImage}
      />

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete template"
        description={
          <>Delete {deleting?.name}? Servers built from it are unaffected.</>
        }
        confirmLabel="Delete"
        pending={removeTemplate.isPending}
        onConfirm={() => {
          if (deleting) removeTemplate.mutate(deleting.id)
        }}
      />
    </>
  )
}

function TemplateFields({
  draft,
  groups,
  onChooseSourceType,
  onOpenPicker,
  onChange,
}: {
  draft: TemplateDraft
  groups: MediaGroupView[]
  onChooseSourceType: (sourceType: TemplateSourceType) => void
  onOpenPicker: () => void
  onChange: (draft: TemplateDraft) => void
}) {
  const incusMode = draft.sourceType === "incus"
  const urlMode = draft.sourceType === "url"

  return (
    <>
      <Field id="template-source-type" label="Source type">
        <div id="template-source-type" className="flex gap-2">
          <Button
            type="button"
            variant={incusMode ? "default" : "outline"}
            aria-pressed={incusMode}
            onClick={() => onChooseSourceType("incus")}
          >
            Incus Image
          </Button>
          <Button
            type="button"
            variant={urlMode ? "default" : "outline"}
            aria-pressed={urlMode}
            onClick={() => onChooseSourceType("url")}
          >
            URL
          </Button>
        </div>
      </Field>

      {incusMode ? (
        <>
          <TemplateImageSummary draft={draft} onOpenPicker={onOpenPicker} />
          <TemplateNameField draft={draft} onChange={onChange} />
          <Field id="template-download-mode" label="Download behavior">
            <SelectInput
              id="template-download-mode"
              value={draft.downloadMode}
              onChange={(value) =>
                onChange({
                  ...draft,
                  downloadMode: value === "all_nodes" ? "all_nodes" : "dynamic",
                })
              }
            >
              <SelectOption value="dynamic">Pull dynamically</SelectOption>
              <SelectOption value="all_nodes">
                Download to all nodes
              </SelectOption>
            </SelectInput>
          </Field>
          <TemplateMediaGroupField
            draft={draft}
            groups={groups}
            onChange={onChange}
          />
          <TemplateAdvancedSettings
            draft={draft}
            incusMode
            onChange={onChange}
          />
        </>
      ) : null}

      {urlMode ? (
        <>
          <Field id="template-source" label="Source URL">
            <Input
              id="template-source"
              required
              value={draft.source}
              onChange={(event) =>
                onChange({ ...draft, source: event.target.value })
              }
            />
          </Field>
          <TemplateNameField draft={draft} onChange={onChange} />
          <TemplateMediaGroupField
            draft={draft}
            groups={groups}
            onChange={onChange}
          />
          <TemplateAdvancedSettings
            draft={draft}
            incusMode={false}
            onChange={onChange}
          />
        </>
      ) : null}
    </>
  )
}

function TemplateImageSummary({
  draft,
  onOpenPicker,
}: {
  draft: TemplateDraft
  onOpenPicker: () => void
}) {
  const selected = draft.imageAlias !== ""

  return (
    <Field id="template-image-summary" label="Incus image">
      <div
        id="template-image-summary"
        className="flex items-center gap-2 rounded-md border border-border p-2"
      >
        {selected ? (
          <>
            <OsArtwork distribution={draft.distribution} />
            <div className="flex min-w-0 flex-1 flex-col">
              <span className="truncate font-medium">
                {draft.distribution} {draft.version}
              </span>
              <span className="truncate text-xs text-muted-foreground">
                {draft.variant} · {draft.architecture} · {draft.imageAlias}
              </span>
            </div>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={onOpenPicker}
            >
              Change image
            </Button>
          </>
        ) : (
          <>
            <span className="flex-1 text-sm text-muted-foreground">
              No image selected
            </span>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={onOpenPicker}
            >
              Choose Incus image
            </Button>
          </>
        )}
      </div>
    </Field>
  )
}

function TemplateNameField({
  draft,
  onChange,
}: {
  draft: TemplateDraft
  onChange: (draft: TemplateDraft) => void
}) {
  return (
    <Field id="template-name" label="Name">
      <Input
        id="template-name"
        required
        value={draft.name}
        onChange={(event) => onChange({ ...draft, name: event.target.value })}
      />
    </Field>
  )
}

function TemplateMediaGroupField({
  draft,
  groups,
  onChange,
}: {
  draft: TemplateDraft
  groups: MediaGroupView[]
  onChange: (draft: TemplateDraft) => void
}) {
  return (
    <Field id="template-media-group" label="Media group">
      <SelectInput
        id="template-media-group"
        value={draft.mediaGroup}
        onChange={(mediaGroup) => onChange({ ...draft, mediaGroup })}
      >
        <SelectOption value="">No media group</SelectOption>
        {groups.map((group) => (
          <SelectOption key={group.id} value={group.id}>
            {group.name}
          </SelectOption>
        ))}
      </SelectInput>
    </Field>
  )
}

function TemplateAdvancedSettings({
  draft,
  incusMode,
  onChange,
}: {
  draft: TemplateDraft
  incusMode: boolean
  onChange: (draft: TemplateDraft) => void
}) {
  return (
    <Accordion
      key={draft.sourceType}
      type="single"
      collapsible
      defaultValue={incusMode ? undefined : "advanced"}
    >
      <AccordionItem value="advanced">
        <AccordionTrigger>Advanced settings</AccordionTrigger>
        <AccordionContent>
          <div className="flex flex-col gap-3">
            <Field id="template-distribution" label="Distribution">
              <Input
                id="template-distribution"
                required
                value={draft.distribution}
                onChange={(event) =>
                  onChange({ ...draft, distribution: event.target.value })
                }
              />
            </Field>
            <Field id="template-release" label="Release">
              <Input
                id="template-release"
                required
                value={draft.version}
                onChange={(event) =>
                  onChange({ ...draft, version: event.target.value })
                }
              />
            </Field>
            <Field id="template-variant" label="Variant">
              <Input
                id="template-variant"
                required
                value={draft.variant}
                onChange={(event) =>
                  onChange({ ...draft, variant: event.target.value })
                }
              />
            </Field>
            <Field id="template-architecture" label="Architecture">
              <Input
                id="template-architecture"
                required
                value={draft.architecture}
                onChange={(event) =>
                  onChange({ ...draft, architecture: event.target.value })
                }
              />
            </Field>
            <Field id="template-format" label="Format">
              <Input
                id="template-format"
                required
                value={draft.format}
                onChange={(event) =>
                  onChange({ ...draft, format: event.target.value })
                }
              />
            </Field>
            <Field id="template-kind" label="Kind">
              <SelectInput
                id="template-kind"
                value={draft.kind}
                onChange={(kind) => onChange({ ...draft, kind })}
              >
                <SelectOption value="vm">VM</SelectOption>
                <SelectOption value="container">Container</SelectOption>
              </SelectInput>
            </Field>
            {incusMode ? (
              <Field id="template-source" label="Source">
                <Input id="template-source" readOnly value={draft.source} />
              </Field>
            ) : null}
          </div>
        </AccordionContent>
      </AccordionItem>
    </Accordion>
  )
}

function IncusImagePicker({
  open,
  onOpenChange,
  nodes,
  images,
  selectedNodeId,
  placementError,
  catalogError,
  onSelectNode,
  onSelect,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  nodes: PlacementView[]
  images: OsImageView[]
  selectedNodeId: string
  placementError: unknown
  catalogError: unknown
  onSelectNode: (nodeId: string) => void
  onSelect: (image: OsImageView) => void
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Choose an Incus image</DialogTitle>
          <DialogDescription>
            Pick a node, then choose an image from its catalog.
          </DialogDescription>
        </DialogHeader>
        {open ? (
          <IncusImagePickerBody
            nodes={nodes}
            images={images}
            selectedNodeId={selectedNodeId}
            placementError={placementError}
            catalogError={catalogError}
            onSelectNode={onSelectNode}
            onSelect={onSelect}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function IncusImagePickerBody({
  nodes,
  images,
  selectedNodeId,
  placementError,
  catalogError,
  onSelectNode,
  onSelect,
}: {
  nodes: PlacementView[]
  images: OsImageView[]
  selectedNodeId: string
  placementError: unknown
  catalogError: unknown
  onSelectNode: (nodeId: string) => void
  onSelect: (image: OsImageView) => void
}) {
  const [search, setSearch] = useState("")
  const query = search.trim().toLowerCase()
  const visibleImages = images.filter((image) => imageMatches(image, query))
  const hasNode = selectedNodeId !== ""

  return (
    <>
      <Field id="template-node" label="Node">
        <SelectInput
          id="template-node"
          value={selectedNodeId}
          placeholder="Select node"
          onChange={onSelectNode}
        >
          {nodes.map((node) => (
            <SelectOption key={node.id} value={node.id}>
              {node.name}
            </SelectOption>
          ))}
        </SelectInput>
      </Field>
      <ErrorAlert error={placementError} />
      <Input
        aria-label="Search images"
        placeholder="Search images…"
        value={search}
        onChange={(event) => setSearch(event.target.value)}
      />
      <ErrorAlert error={catalogError} />
      <div className="flex max-h-72 flex-col gap-1 overflow-y-auto">
        {!hasNode ? (
          <p className="px-2 py-1.5 text-sm text-muted-foreground">
            Select a node to load its images.
          </p>
        ) : visibleImages.length === 0 ? (
          <p className="px-2 py-1.5 text-sm text-muted-foreground">
            No images match your search.
          </p>
        ) : (
          visibleImages.map((image) => (
            <button
              key={image.alias}
              type="button"
              className="flex w-full items-center gap-2 rounded-md border border-transparent px-2 py-1.5 text-left transition-colors hover:bg-muted focus-visible:border-ring focus-visible:outline-none"
              onClick={() => onSelect(image)}
            >
              <OsArtwork distribution={image.distribution} />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-sm font-medium">
                  {image.distribution} {image.release}
                </span>
                <span className="truncate text-xs text-muted-foreground">
                  {image.variant} · {image.architecture} · {image.alias}
                </span>
              </span>
              <span className="shrink-0 text-xs text-muted-foreground">
                {imageSupports(image)}
              </span>
            </button>
          ))
        )}
      </div>
    </>
  )
}
