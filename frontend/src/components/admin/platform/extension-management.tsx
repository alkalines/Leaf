import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useRef, useState } from "react"
import { toast } from "sonner"
import {
  disableExtension,
  type ExtensionView,
  enableExtension,
  getExtensionSettings,
  importExtension,
  installExtension,
  listExtensions,
  reorderExtensions,
  saveExtensionSettings,
  uninstallExtension,
  updateExtension,
  updateExtensionFromSource,
} from "@/client"
import { Badge, extensionStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  DataTable,
  Field,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { ExtensionSettingsForm } from "./extension-settings-form"

/// Every discovered extension, optionally filtered by category.
export async function fetchExtensions(category = ""): Promise<ExtensionView[]> {
  const { data } = await listExtensions({
    query: category === "" ? undefined : { category },
    throwOnError: true,
  })

  return data?.data ?? []
}

/// Read an archive file into the byte array the generated import route expects.
async function archiveBody(file: File): Promise<Array<number>> {
  const bytes = await new Promise<Uint8Array>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      if (reader.result instanceof ArrayBuffer) {
        resolve(new Uint8Array(reader.result))
      } else {
        reject(new Error("Could not read the archive file."))
      }
    }
    reader.onerror = () => {
      reject(reader.error ?? new Error("Could not read the archive file."))
    }
    reader.readAsArrayBuffer(file)
  })
  // The generated client passes the body to fetch unchanged; a typed array
  // sends raw bytes, while a plain number array would be coerced to text.
  return bytes as unknown as Array<number>
}

function UpdateArchiveButton({
  extension,
  disabled,
  onFile,
}: {
  extension: ExtensionView
  disabled: boolean
  onFile: (file: File) => void
}) {
  const input = useRef<HTMLInputElement>(null)
  const name = extension.name ?? extension.id
  const { t } = useTranslation()

  return (
    <>
      <input
        ref={input}
        type="file"
        className="sr-only"
        aria-label={t("admin.extensions.updateFromArchive", { name })}
        accept=".zip,application/zip"
        onChange={(event) => {
          const file = event.target.files?.[0]
          if (file) {
            onFile(file)
          }
          event.target.value = ""
        }}
      />
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-label={t("admin.extensions.updateArchiveLabel", { name })}
        disabled={disabled}
        onClick={() => input.current?.click()}
      >
        {t("admin.extensions.updateArchive")}
      </Button>
    </>
  )
}

function ExtensionSettingsPanel({
  extension,
  canUpdate,
}: {
  extension: ExtensionView
  canUpdate: boolean
}) {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
  const form = useQuery({
    queryKey: ["admin", "extensions", extension.id, "settings"],
    queryFn: async () => {
      try {
        const { data } = await getExtensionSettings({
          path: { id: extension.id },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
  const save = useMutation({
    mutationFn: async (values: Record<string, string>) => {
      const { data } = await saveExtensionSettings({
        path: { id: extension.id },
        body: { values },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(
        ["admin", "extensions", extension.id, "settings"],
        data,
      )
      toast.success(t("admin.extensions.settingsSaved"))
      void queryClient.invalidateQueries({ queryKey: ["admin", "extensions"] })
    },
  })

  return (
    <div className="flex flex-col gap-3">
      {form.error ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(form.error)}
        </p>
      ) : null}
      {form.data ? (
        <ExtensionSettingsForm
          extensionName={extension.name ?? extension.id}
          fields={form.data.fields.map((field) => ({
            ...field,
            default: field.default ?? null,
          }))}
          disabled={!canUpdate}
          saving={save.isPending}
          error={save.error ? errorMessage(save.error) : null}
          onSave={(values) => save.mutate(values)}
        />
      ) : form.isPending ? (
        <p className="text-sm text-muted-foreground">
          {t("admin.extensions.loadingSettings")}
        </p>
      ) : null}
    </div>
  )
}

/// Installed extensions, their lifecycle actions, load order, and settings.
export function ExtensionManagement({ canUpdate }: { canUpdate: boolean }) {
  const [category, setCategory] = useState("")
  const { t } = useTranslation()
  const [importFile, setImportFile] = useState<File | null>(null)
  const [importChecksum, setImportChecksum] = useText()
  const [installUrl, setInstallUrl] = useText()
  const [installChecksum, setInstallChecksum] = useText()
  const [selectedId, setSelectedId] = useState<string | null>(null)

  const extensions = useList(["admin", "extensions", category], () =>
    fetchExtensions(category),
  )
  const allExtensions = useList(["admin", "extensions", ""], () =>
    fetchExtensions(""),
  )
  const ordered = allExtensions.data ?? extensions.data ?? []
  const selected =
    ordered.find((extension) => extension.id === selectedId) ?? null

  const invalidate = [["admin", "extensions"]]

  const importArchive = useAction(
    async (input: { file: File; checksum: string }) => {
      const checksum = input.checksum.trim()
      const { data } = await importExtension({
        body: await archiveBody(input.file),
        query: checksum === "" ? undefined : { checksum },
        throwOnError: true,
      })

      toast.success(
        t("admin.extensions.imported", { name: data.name ?? data.id }),
      )
    },
    invalidate,
  )
  const installFromUrl = useAction(
    async (input: { url: string; checksum: string }) => {
      const checksum = input.checksum.trim()
      const { data } = await installExtension({
        body: {
          url: input.url.trim(),
          checksum: checksum === "" ? null : checksum,
        },
        throwOnError: true,
      })

      toast.success(
        t("admin.extensions.installedToast", { name: data.name ?? data.id }),
      )
    },
    invalidate,
  )
  const toggleEnabled = useAction(async (extension: ExtensionView) => {
    if (extension.enabled) {
      await disableExtension({
        path: { id: extension.id },
        throwOnError: true,
      })
      toast.success(
        t("admin.extensions.disabledToast", {
          name: extension.name ?? extension.id,
        }),
      )
    } else {
      await enableExtension({
        path: { id: extension.id },
        throwOnError: true,
      })
      toast.success(
        t("admin.extensions.enabledToast", {
          name: extension.name ?? extension.id,
        }),
      )
    }
  }, invalidate)
  const updateFromSource = useAction(async (id: string) => {
    const { data } = await updateExtensionFromSource({
      path: { id },
      throwOnError: true,
    })

    toast.success(
      t("admin.extensions.updatedToast", { name: data.name ?? data.id }),
    )
  }, invalidate)
  const updateArchive = useAction(
    async (input: { extension: ExtensionView; file: File }) => {
      const { data } = await updateExtension({
        path: { id: input.extension.id },
        body: await archiveBody(input.file),
        throwOnError: true,
      })

      toast.success(
        t("admin.extensions.updatedToast", { name: data.name ?? data.id }),
      )
    },
    invalidate,
  )
  const uninstall = useAction(async (extension: ExtensionView) => {
    await uninstallExtension({
      path: { id: extension.id },
      throwOnError: true,
    })
    toast.success(
      t("admin.extensions.uninstalledToast", {
        name: extension.name ?? extension.id,
      }),
    )
    if (selectedId === extension.id) {
      setSelectedId(null)
    }
  }, invalidate)
  const reorder = useAction(async (ids: string[]) => {
    await reorderExtensions({ body: { ids }, throwOnError: true })
    toast.success(t("admin.extensions.orderSaved"))
  }, invalidate)

  function moveExtension(id: string, offset: number) {
    const ids = ordered.map((extension) => extension.id)
    const index = ids.indexOf(id)
    const target = index + offset
    if (index < 0 || target < 0 || target >= ids.length) {
      return
    }
    const moved = ids[index]
    const swapped = ids[target]
    if (moved === undefined || swapped === undefined) {
      return
    }
    ids[index] = swapped
    ids[target] = moved
    reorder.mutate(ids)
  }

  const listError =
    extensions.error ??
    allExtensions.error ??
    toggleEnabled.error ??
    updateFromSource.error ??
    updateArchive.error ??
    uninstall.error ??
    reorder.error

  return (
    <div className="flex flex-col gap-6">
      <Section title={t("admin.extensions.installed")} error={listError}>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extension-category-filter">
            {t("admin.extensions.filterCategory")}
          </Label>
          <SelectInput
            id="extension-category-filter"
            value={category}
            onChange={setCategory}
            className="w-48"
          >
            <SelectOption value="">
              {t("admin.extensions.allCategories")}
            </SelectOption>
            <SelectOption value="extension">
              {t("admin.extensions.categoryExtension")}
            </SelectOption>
            <SelectOption value="language">
              {t("admin.extensions.categoryLanguage")}
            </SelectOption>
          </SelectInput>
        </div>
        <DataTable
          rows={extensions.data ?? []}
          rowKey={(row) => row.id}
          empty={t("admin.extensions.noInstalled")}
          columns={[
            {
              header: t("common.name"),
              render: (row) => (
                <div className="flex flex-col">
                  <span className="font-medium">{row.name ?? row.id}</span>
                  <span className="text-xs text-muted-foreground">
                    {row.id}
                  </span>
                </div>
              ),
            },
            {
              header: t("common.version"),
              render: (row) => (
                <span className="flex items-center gap-2">
                  {row.version ?? t("admin.extensions.unknown")}
                  {row.update_available ? (
                    <Badge variant="outline">
                      {t("admin.extensions.updateAvailable", {
                        version: row.update_available,
                      })}
                    </Badge>
                  ) : null}
                </span>
              ),
            },
            {
              header: t("admin.extensions.category"),
              render: (row) => row.category ?? t("admin.extensions.unknown"),
            },
            {
              header: t("common.status"),
              render: (row) => (
                <div className="flex flex-col gap-1">
                  <Badge variant={extensionStatusTone(row.status.state)}>
                    {row.status.state}
                  </Badge>
                  {row.status.message ? (
                    <span className="text-xs text-destructive">
                      {row.status.message}
                    </span>
                  ) : null}
                </div>
              ),
            },
            {
              header: t("admin.extensions.order"),
              render: (row) => row.load_order,
            },
            {
              header: "",
              render: (row) => {
                const name = row.name ?? row.id
                const index = ordered.findIndex(
                  (extension) => extension.id === row.id,
                )
                const busy =
                  toggleEnabled.isPending ||
                  updateFromSource.isPending ||
                  updateArchive.isPending ||
                  uninstall.isPending ||
                  reorder.isPending

                return (
                  <span className="flex flex-wrap gap-2">
                    {canUpdate ? (
                      <>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          aria-label={t(
                            row.enabled
                              ? "admin.extensions.disableName"
                              : "admin.extensions.enableName",
                            { name },
                          )}
                          disabled={busy}
                          onClick={() => toggleEnabled.mutate(row)}
                        >
                          {row.enabled
                            ? t("common.disable")
                            : t("common.enable")}
                        </Button>
                        {row.update_available ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            aria-label={t("admin.extensions.updateName", {
                              name,
                            })}
                            disabled={busy}
                            onClick={() => updateFromSource.mutate(row.id)}
                          >
                            {t("admin.extensions.update")}
                          </Button>
                        ) : null}
                        <UpdateArchiveButton
                          extension={row}
                          disabled={busy}
                          onFile={(file) =>
                            updateArchive.mutate({ extension: row, file })
                          }
                        />
                      </>
                    ) : null}
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      aria-label={t("admin.extensions.settingsName", {
                        name,
                      })}
                      onClick={() => setSelectedId(row.id)}
                    >
                      {t("admin.extensions.settings")}
                    </Button>
                    {canUpdate ? (
                      <>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          aria-label={t("admin.extensions.moveUp", { name })}
                          disabled={busy || index <= 0}
                          onClick={() => moveExtension(row.id, -1)}
                        >
                          {t("admin.extensions.up")}
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          aria-label={t("admin.extensions.moveDown", { name })}
                          disabled={
                            busy || index < 0 || index >= ordered.length - 1
                          }
                          onClick={() => moveExtension(row.id, 1)}
                        >
                          {t("admin.extensions.down")}
                        </Button>
                        <Button
                          type="button"
                          variant="destructive"
                          size="sm"
                          aria-label={t("admin.extensions.uninstallName", {
                            name,
                          })}
                          disabled={busy}
                          onClick={() => uninstall.mutate(row)}
                        >
                          {t("admin.extensions.uninstall")}
                        </Button>
                      </>
                    ) : null}
                  </span>
                )
              },
            },
          ]}
        />
      </Section>

      {canUpdate ? (
        <Section
          title={t("admin.extensions.importExtension")}
          error={importArchive.error ?? installFromUrl.error}
        >
          <div className="flex flex-col gap-4">
            <div className="flex flex-wrap items-end gap-3">
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="extension-import-file">
                  {t("admin.extensions.extensionArchive")}
                </Label>
                <Input
                  id="extension-import-file"
                  type="file"
                  accept=".zip,application/zip"
                  onChange={(event) =>
                    setImportFile(event.target.files?.[0] ?? null)
                  }
                />
              </div>
              <Field
                id="extension-import-checksum"
                label={t("admin.extensions.archiveChecksum")}
                value={importChecksum}
                onChange={setImportChecksum}
                placeholder="SHA-256"
              />
              <Button
                type="button"
                disabled={importArchive.isPending || importFile === null}
                onClick={() => {
                  if (importFile) {
                    importArchive.mutate({
                      file: importFile,
                      checksum: importChecksum,
                    })
                  }
                }}
              >
                {importArchive.isPending
                  ? t("admin.extensions.importing")
                  : t("admin.extensions.importArchive")}
              </Button>
            </div>
            <div className="flex flex-wrap items-end gap-3">
              <Field
                id="extension-install-url"
                label={t("admin.extensions.installUrl")}
                value={installUrl}
                onChange={setInstallUrl}
                placeholder="https://..."
              />
              <Field
                id="extension-install-checksum"
                label={t("admin.extensions.urlChecksum")}
                value={installChecksum}
                onChange={setInstallChecksum}
                placeholder="SHA-256"
              />
              <Button
                type="button"
                disabled={installFromUrl.isPending || installUrl.trim() === ""}
                onClick={() =>
                  installFromUrl.mutate({
                    url: installUrl,
                    checksum: installChecksum,
                  })
                }
              >
                {installFromUrl.isPending
                  ? t("admin.extensions.installing")
                  : t("admin.extensions.installFromUrl")}
              </Button>
            </div>
          </div>
        </Section>
      ) : null}

      {selected ? (
        <div className="flex flex-col gap-3">
          <div className="flex justify-end">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setSelectedId(null)}
            >
              {t("admin.extensions.closeSettings")}
            </Button>
          </div>
          <ExtensionSettingsPanel extension={selected} canUpdate={canUpdate} />
        </div>
      ) : null}
    </div>
  )
}
