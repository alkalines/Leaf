import { useState } from "react"
import {
  createDistribution,
  createTemplate,
  deleteDistribution,
  deleteTemplate,
  listDistributions,
  listTemplates,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

/// OS templates and their distributions.
export function AdminMediaTemplatesScreen() {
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

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="OS Templates"
        description="Templates and distributions used to create and rebuild servers."
      />

      <Section
        title="Templates"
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
        </FormRow>
        <DataTable
          rows={templates.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Distribution", render: (row) => row.distribution },
            { header: "Version", render: (row) => row.version },
            { header: "Architecture", render: (row) => row.architecture },
            { header: "Format", render: (row) => row.format },
            {
              header: "Status",
              render: (row) => (
                <Badge variant={row.enabled ? "default" : "outline"}>
                  {row.status}
                </Badge>
              ),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeTemplate.isPending}
                  onClick={() => removeTemplate.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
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
    </div>
  )
}
