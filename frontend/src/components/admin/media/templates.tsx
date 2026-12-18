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
import { useTranslation } from "@/lib/i18n"

/// OS templates and their distributions.
export function AdminMediaTemplatesScreen() {
  const { t } = useTranslation()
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
        title={t("admin.media.templatesTitle")}
        description={t("admin.media.templatesDesc")}
      />

      <Section
        title={t("admin.media.templates")}
        description={t("admin.media.templatesSectionDesc")}
        error={
          templates.error ?? createTemplateAction.error ?? removeTemplate.error
        }
      >
        <FormRow
          submit={t("admin.media.addTemplate")}
          pending={createTemplateAction.isPending}
          onSubmit={() => createTemplateAction.mutate(undefined)}
        >
          <Field
            id="template-name"
            label={t("common.name")}
            value={templateName}
            onChange={setTemplateName}
            required
          />
          <Field
            id="template-distribution"
            label={t("common.distribution")}
            value={templateDist}
            onChange={setTemplateDist}
            required
          />
          <Field
            id="template-version"
            label={t("common.version")}
            value={templateVersion}
            onChange={setTemplateVersion}
            required
          />
          <Field
            id="template-architecture"
            label={t("common.architecture")}
            value={templateArch}
            onChange={setTemplateArch}
            required
          />
          <Field
            id="template-format"
            label={t("common.format")}
            value={templateFormat}
            onChange={setTemplateFormat}
            required
          />
          <Field
            id="template-source"
            label={t("common.source")}
            value={templateSource}
            onChange={setTemplateSource}
            required
          />
        </FormRow>
        <DataTable
          rows={templates.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.distribution"),
              render: (row) => row.distribution,
            },
            { header: t("common.version"), render: (row) => row.version },
            {
              header: t("common.architecture"),
              render: (row) => row.architecture,
            },
            { header: t("common.format"), render: (row) => row.format },
            {
              header: t("common.status"),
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
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.media.distributions")}
        description={t("admin.media.distributionsDesc")}
        error={
          distributions.error ?? createDist.error ?? removeDistribution.error
        }
      >
        <FormRow
          submit={t("admin.media.addDistribution")}
          pending={createDist.isPending}
          onSubmit={() => createDist.mutate(undefined)}
        >
          <Field
            id="dist-name"
            label={t("common.name")}
            value={distName}
            onChange={setDistName}
            required
          />
          <Field
            id="dist-family"
            label={t("common.family")}
            value={distFamily}
            onChange={setDistFamily}
            required
          />
          <Field
            id="dist-version"
            label={t("common.version")}
            value={distVersion}
            onChange={setDistVersion}
            required
          />
          <Field
            id="dist-architecture"
            label={t("common.architecture")}
            value={distArch}
            onChange={setDistArch}
            required
          />
        </FormRow>
        <DataTable
          rows={distributions.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.family"), render: (row) => row.family },
            { header: t("common.version"), render: (row) => row.version },
            {
              header: t("common.architecture"),
              render: (row) => row.architecture,
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeDistribution.isPending}
                  onClick={() => removeDistribution.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
