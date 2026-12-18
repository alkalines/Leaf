import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import {
  createDistribution,
  createTemplate,
  deleteDistribution,
  deleteTemplate,
  listDistributions,
  listTemplates,
  type MediaGroupView,
  type TemplateView,
} from "@/client"
import { DataGridCard } from "@/components/data-grid"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { OsArtwork } from "./os-artwork"

/// OS templates and their distributions, stacked without a page header.
export function AdminMediaTemplatesSections({
  groups,
}: {
  groups: MediaGroupView[]
}) {
  const templates = useList(["media", "templates"], async () => {
    const { data } = await listTemplates({ throwOnError: true })

    return data?.data ?? []
  })
  const distributions = useList(["media", "distributions"], async () => {
    const { data } = await listDistributions({ throwOnError: true })

    return data?.data ?? []
  })

  const invalidate = [
    ["media", "templates"],
    ["media", "distributions"],
  ]

  const removeTemplate = useAction(
    (id: string) => deleteTemplate({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeDistribution = useAction(
    (id: string) => deleteDistribution({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [templateName, setTemplateName] = useState("")
  const [templateDist, setTemplateDist] = useState("")
  const [templateVersion, setTemplateVersion] = useState("")
  const [templateArch, setTemplateArch] = useState("x86_64")
  const [templateFormat, setTemplateFormat] = useState("qcow2")
  const [templateSource, setTemplateSource] = useState("")
  const [templateGroup, setTemplateGroup] = useState("")

  const createTemplateAction = useAction(async () => {
    await createTemplate({
      body: {
        name: templateName,
        distribution: templateDist,
        version: templateVersion,
        architecture: templateArch,
        format: templateFormat,
        source: templateSource,
        source_kind: "url",
        media_group: templateGroup === "" ? null : templateGroup,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [distName, setDistName] = useText()
  const [distFamily, setDistFamily] = useText()
  const [distVersion, setDistVersion] = useText()
  const [distArch, setDistArch] = useText("x86_64")
  const createDist = useAction(async () => {
    await createDistribution({
      body: {
        name: distName,
        family: distFamily,
        version: distVersion,
        architecture: distArch,
      },
      throwOnError: true,
    })
  }, invalidate)

  const columns: ColumnDef<DataGridFeatures, TemplateView>[] = [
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
        <DataGridColumnHeader title="Distribution" column={column} visibility />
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
        <DataGridColumnHeader title="Architecture" column={column} visibility />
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
        <DataGridColumnHeader title="Media group" column={column} visibility />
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
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <Button
          variant="destructive"
          size="sm"
          disabled={removeTemplate.isPending}
          onClick={() => removeTemplate.mutate(row.original.id)}
        >
          Delete
        </Button>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
  ]

  return (
    <>
      <Section
        title="OS Templates"
        description="OS templates used to create and rebuild servers."
        error={
          templates.error ?? createTemplateAction.error ?? removeTemplate.error
        }
      >
        <FormRow
          submit="Add template"
          pending={createTemplateAction.isPending}
          onSubmit={() => createTemplateAction.mutate(undefined)}
        >
          <Field
            id="template-name"
            label="Name"
            value={templateName}
            onChange={setTemplateName}
            required
          />
          <Field
            id="template-distribution"
            label="Distribution"
            value={templateDist}
            onChange={setTemplateDist}
            required
          />
          <Field
            id="template-version"
            label="Version"
            value={templateVersion}
            onChange={setTemplateVersion}
            required
          />
          <Field
            id="template-architecture"
            label="Architecture"
            value={templateArch}
            onChange={setTemplateArch}
            required
          />
          <Field
            id="template-format"
            label="Format"
            value={templateFormat}
            onChange={setTemplateFormat}
            required
          />
          <Field
            id="template-source"
            label="Source"
            value={templateSource}
            onChange={setTemplateSource}
            required
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="template-media-group"
              value={templateGroup}
              onChange={setTemplateGroup}
            >
              <SelectOption value="">No media group</SelectOption>
              {groups.map((group) => (
                <SelectOption key={group.id} value={group.id}>
                  {group.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
        </FormRow>
        <DataGridCard
          title="Template library"
          description="OS templates with automatic artwork and media group overrides."
          columns={columns}
          data={templates.data ?? []}
          getRowId={(row) => row.id}
        />
      </Section>

      <Section
        title="Distributions"
        description="Distribution metadata attached to templates."
        error={
          distributions.error ?? createDist.error ?? removeDistribution.error
        }
      >
        <FormRow
          submit="Add distribution"
          pending={createDist.isPending}
          onSubmit={() => createDist.mutate(undefined)}
        >
          <Field
            id="dist-name"
            label="Name"
            value={distName}
            onChange={setDistName}
            required
          />
          <Field
            id="dist-family"
            label="Family"
            value={distFamily}
            onChange={setDistFamily}
            required
          />
          <Field
            id="dist-version"
            label="Version"
            value={distVersion}
            onChange={setDistVersion}
            required
          />
          <Field
            id="dist-architecture"
            label="Architecture"
            value={distArch}
            onChange={setDistArch}
            required
          />
        </FormRow>
        <DataTable
          rows={distributions.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Family", render: (row) => row.family },
            { header: "Version", render: (row) => row.version },
            { header: "Architecture", render: (row) => row.architecture },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeDistribution.isPending}
                  onClick={() => removeDistribution.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </>
  )
}
