import { useState } from "react"
import {
  checkEggUpdate,
  createEgg,
  createEggVariable,
  deleteEgg,
  deleteEggVariable,
  type EggDocumentRequest,
  type EggView,
  exportEgg,
  importEgg,
  importEggFromCatalogOrUrl,
  listEggCatalog,
  listEggs,
  listEggVariables,
  refreshEggCatalog,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

function splitList(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

/// Egg templates, their variables, document import and export, and the
/// cached catalog.
export function EggsScreen() {
  const account = useSession().data
  const { t } = useTranslation()
  const canCreate = account ? hasPermission(account, "egg create") : false
  const canUpdate = account ? hasPermission(account, "egg update") : false
  const canDelete = account ? hasPermission(account, "egg delete") : false

  const [name, setName] = useText()
  const [identifier, setIdentifier] = useText()
  const [author, setAuthor] = useText()
  const [description, setDescription] = useText()
  const [images, setImages] = useText()
  const [startups, setStartups] = useText()
  const [updateUrl, setUpdateUrl] = useText()
  const [features, setFeatures] = useText()
  const [tags, setTags] = useText()
  const [selectedEggId, setSelectedEggId] = useState<string | null>(null)
  const [variableName, setVariableName] = useText()
  const [variableEnv, setVariableEnv] = useText()
  const [variableDefault, setVariableDefault] = useText()
  const [variableRules, setVariableRules] = useText()
  const [catalogSearch, setCatalogSearch] = useText()
  const [importUrl, setImportUrl] = useText()
  const [importDocument, setImportDocument] = useText()
  const [exported, setExported] = useState<EggView | null>(null)

  const eggs = useList(["admin", "eggs"], async () => {
    const { data } = await listEggs({ throwOnError: true })

    return data?.data ?? []
  })
  const catalog = useList(["admin", "egg-catalog", catalogSearch], async () => {
    const { data } = await listEggCatalog({
      query: {
        search: catalogSearch.trim() === "" ? undefined : catalogSearch,
        per_page: 50,
      },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const variables = useList(
    ["admin", "eggs", selectedEggId, "variables"],
    async () => {
      if (selectedEggId === null) {
        return []
      }
      const { data } = await listEggVariables({
        path: { id: selectedEggId },
        throwOnError: true,
      })

      return data?.data ?? []
    },
  )

  const invalidateEggs = [["admin", "eggs"]]
  const create = useAction(async () => {
    await createEgg({
      body: {
        name,
        identifier,
        author,
        description,
        docker_images: splitList(images),
        startup_commands: splitList(startups),
        features: splitList(features),
        tags: splitList(tags),
        update_url: updateUrl.trim() === "" ? null : updateUrl,
      },
      throwOnError: true,
    })
  }, invalidateEggs)
  const remove = useAction(
    (id: string) => deleteEgg({ path: { id }, throwOnError: true }),
    invalidateEggs,
  )
  const checkUpdate = useAction(
    (id: string) => checkEggUpdate({ path: { id }, throwOnError: true }),
    invalidateEggs,
  )
  const exportEggAction = useAction(async (id: string) => {
    await exportEgg({
      path: { id },
      query: { format: "json" },
      throwOnError: true,
    })
    const egg = eggs.data?.find((entry) => entry.id === id) ?? null
    setExported(egg)
  }, invalidateEggs)
  const importFromUrl = useAction(async () => {
    await importEggFromCatalogOrUrl({
      body: {
        identifier: null,
        url: importUrl.trim() === "" ? null : importUrl.trim(),
      },
      throwOnError: true,
    })
  }, [...invalidateEggs, ["admin", "egg-catalog"]])
  const importCatalogEntry = useAction(
    (identifierValue: string) =>
      importEggFromCatalogOrUrl({
        body: { identifier: identifierValue, url: null },
        throwOnError: true,
      }),
    [...invalidateEggs, ["admin", "egg-catalog"]],
  )
  const importDocumentAction = useAction(async () => {
    const document = JSON.parse(importDocument) as EggDocumentRequest
    await importEgg({ body: document, throwOnError: true })
  }, invalidateEggs)
  const refreshCatalog = useAction(
    () => refreshEggCatalog({ throwOnError: true }),
    [["admin", "egg-catalog"]],
  )
  const createVariable = useAction(async () => {
    if (selectedEggId === null) {
      return
    }
    await createEggVariable({
      path: { id: selectedEggId },
      body: {
        name: variableName,
        env_variable: variableEnv,
        default_value: variableDefault,
        rules: splitList(variableRules),
      },
      throwOnError: true,
    })
  }, [["admin", "eggs", selectedEggId, "variables"]])
  const removeVariable = useAction(
    (variableId: string) => {
      if (selectedEggId === null) {
        return Promise.resolve()
      }
      return deleteEggVariable({
        path: { id: selectedEggId, variable_id: variableId },
        throwOnError: true,
      })
    },
    [["admin", "eggs", selectedEggId, "variables"]],
  )

  const failure =
    eggs.error ??
    catalog.error ??
    variables.error ??
    create.error ??
    remove.error ??
    checkUpdate.error ??
    exportEggAction.error ??
    importFromUrl.error ??
    importCatalogEntry.error ??
    importDocumentAction.error ??
    refreshCatalog.error ??
    createVariable.error ??
    removeVariable.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.eggs.title")}
        description={t("admin.eggs.description")}
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {canCreate ? (
        <Section title={t("admin.eggs.create")} error={create.error}>
          <FormRow
            submit={t("admin.eggs.create")}
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <Field
              id="egg-name"
              label={t("common.name")}
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="egg-identifier"
              label={t("common.identifier")}
              value={identifier}
              onChange={setIdentifier}
            />
            <Field
              id="egg-author"
              label={t("admin.eggs.author")}
              value={author}
              onChange={setAuthor}
            />
            <Field
              id="egg-description"
              label={t("common.description")}
              value={description}
              onChange={setDescription}
            />
            <Field
              id="egg-images"
              label={t("admin.eggs.dockerImages")}
              value={images}
              onChange={setImages}
              required
            />
            <Field
              id="egg-startups"
              label={t("admin.eggs.startupCommands")}
              value={startups}
              onChange={setStartups}
              required
            />
            <Field
              id="egg-update-url"
              label={t("admin.eggs.updateUrl")}
              value={updateUrl}
              onChange={setUpdateUrl}
            />
            <Field
              id="egg-features"
              label={t("admin.eggs.features")}
              value={features}
              onChange={setFeatures}
            />
            <Field
              id="egg-tags"
              label={t("admin.eggs.tags")}
              value={tags}
              onChange={setTags}
            />
          </FormRow>
        </Section>
      ) : null}

      <Section title={t("admin.eggs.list")} error={eggs.error}>
        <DataTable
          rows={eggs.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.identifier"),
              render: (row) => row.identifier,
            },
            { header: t("common.version"), render: (row) => row.version },
            {
              header: t("admin.eggs.images"),
              render: (row) => row.docker_images.join(", "),
            },
            {
              header: t("admin.eggs.update"),
              render: (row) =>
                row.update_available ? (
                  <Badge variant="secondary">{row.update_available}</Badge>
                ) : (
                  t("common.current")
                ),
            },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => setSelectedEggId(row.id)}
                  >
                    {t("admin.eggs.variables")}
                  </Button>
                  {canUpdate ? (
                    <>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={checkUpdate.isPending}
                        onClick={() => checkUpdate.mutate(row.id)}
                      >
                        {t("admin.eggs.checkUpdate")}
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={exportEggAction.isPending}
                        onClick={() => exportEggAction.mutate(row.id)}
                      >
                        {t("common.export")}
                      </Button>
                    </>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      {t("common.delete")}
                    </Button>
                  ) : null}
                </span>
              ),
            },
          ]}
        />
        {exported ? (
          <p className="text-sm text-muted-foreground">
            {t("admin.eggs.exported", {
              name: exported.name,
              identifier: exported.identifier,
            })}
          </p>
        ) : null}
      </Section>

      {selectedEggId ? (
        <Section
          title={t("admin.eggs.eggVariables")}
          description={t("admin.eggs.eggVariablesDesc")}
          error={
            variables.error ?? createVariable.error ?? removeVariable.error
          }
        >
          {canUpdate ? (
            <FormRow
              submit={t("admin.eggs.addVariable")}
              pending={createVariable.isPending}
              onSubmit={() => createVariable.mutate(undefined)}
            >
              <Field
                id="variable-name"
                label={t("common.name")}
                value={variableName}
                onChange={setVariableName}
                required
              />
              <Field
                id="variable-env"
                label={t("admin.eggs.envName")}
                value={variableEnv}
                onChange={setVariableEnv}
                required
              />
              <Field
                id="variable-default"
                label={t("admin.eggs.defaultValue")}
                value={variableDefault}
                onChange={setVariableDefault}
              />
              <Field
                id="variable-rules"
                label={t("admin.eggs.rulesComma")}
                value={variableRules}
                onChange={setVariableRules}
              />
            </FormRow>
          ) : null}
          <DataTable
            rows={variables.data ?? []}
            rowKey={(row) => row.id}
            columns={[
              { header: t("common.name"), render: (row) => row.name },
              {
                header: t("common.environment"),
                render: (row) => row.env_variable,
              },
              {
                header: t("common.default"),
                render: (row) => row.default_value,
              },
              {
                header: t("common.rules"),
                render: (row) => row.rules.join(", "),
              },
              {
                header: "",
                render: (row) =>
                  canUpdate ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={removeVariable.isPending}
                      onClick={() => removeVariable.mutate(row.id)}
                    >
                      {t("common.delete")}
                    </Button>
                  ) : null,
              },
            ]}
          />
        </Section>
      ) : null}

      <Section
        title={t("admin.eggs.catalog")}
        description={t("admin.eggs.catalogDesc")}
        error={
          catalog.error ??
          refreshCatalog.error ??
          importFromUrl.error ??
          importCatalogEntry.error
        }
      >
        <FormRow
          submit={t("common.search")}
          pending={false}
          onSubmit={() => {
            void catalog.refetch()
          }}
        >
          <Field
            id="catalog-search"
            label={t("common.search")}
            value={catalogSearch}
            onChange={setCatalogSearch}
          />
          {canUpdate ? (
            <Button
              type="button"
              variant="outline"
              disabled={refreshCatalog.isPending}
              onClick={() => refreshCatalog.mutate(undefined)}
            >
              {t("admin.eggs.refreshCatalog")}
            </Button>
          ) : null}
        </FormRow>
        <DataTable
          rows={catalog.data ?? []}
          rowKey={(row) => row.identifier}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.identifier"),
              render: (row) => row.identifier,
            },
            { header: t("common.version"), render: (row) => row.version },
            {
              header: t("common.tags"),
              render: (row) => row.tags.join(", "),
            },
            {
              header: "",
              render: (row) =>
                canCreate ? (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={importCatalogEntry.isPending}
                    onClick={() => importCatalogEntry.mutate(row.identifier)}
                  >
                    {t("common.import")}
                  </Button>
                ) : null,
            },
          ]}
        />
        {canCreate ? (
          <FormRow
            submit={t("admin.eggs.importFromUrl")}
            pending={importFromUrl.isPending}
            onSubmit={() => importFromUrl.mutate(undefined)}
          >
            <Field
              id="egg-import-url"
              label={t("admin.eggs.documentUrl")}
              value={importUrl}
              onChange={setImportUrl}
              required
            />
          </FormRow>
        ) : null}
      </Section>

      {canCreate ? (
        <Section
          title={t("admin.eggs.importDocument")}
          description={t("admin.eggs.importDocumentDesc")}
          error={importDocumentAction.error}
        >
          <Textarea
            aria-label={t("admin.eggs.eggDocument")}
            rows={6}
            value={importDocument}
            onChange={(event) => setImportDocument(event.target.value)}
          />
          <div className="flex justify-end">
            <Button
              type="button"
              disabled={importDocumentAction.isPending}
              onClick={() => importDocumentAction.mutate(undefined)}
            >
              {t("admin.eggs.importDocumentSubmit")}
            </Button>
          </div>
        </Section>
      ) : null}
    </div>
  )
}
