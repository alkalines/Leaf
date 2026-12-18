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
  updateHubExtension,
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
import { ExtensionSettingsForm } from "./extension-settings-form"

/// Every discovered extension, optionally filtered by category.
export async function fetchExtensions(category = ""): Promise<ExtensionView[]> {
  const { data } = await listExtensions({
    query: category === "" ? undefined : { category },
    throwOnError: true,
  })

  return data ?? []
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

  return (
    <>
      <input
        ref={input}
        type="file"
        className="sr-only"
        aria-label={`Update ${name} from archive`}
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
        aria-label={`Update ${name} archive`}
        disabled={disabled}
        onClick={() => input.current?.click()}
      >
        Update archive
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
      toast.success("Extension settings saved.")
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
        <p className="text-sm text-muted-foreground">Loading settings...</p>
      ) : null}
    </div>
  )
}

/// Installed extensions, their lifecycle actions, load order, and settings.
export function ExtensionManagement({ canUpdate }: { canUpdate: boolean }) {
  const [category, setCategory] = useState("")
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

      toast.success(`Imported ${data.name ?? data.id}.`)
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

      toast.success(`Installed ${data.name ?? data.id}.`)
    },
    invalidate,
  )
  const toggleEnabled = useAction(async (extension: ExtensionView) => {
    if (extension.enabled) {
      await disableExtension({
        path: { id: extension.id },
        throwOnError: true,
      })
      toast.success(`Disabled ${extension.name ?? extension.id}.`)
    } else {
      await enableExtension({
        path: { id: extension.id },
        throwOnError: true,
      })
      toast.success(`Enabled ${extension.name ?? extension.id}.`)
    }
  }, invalidate)
  const updateFromHub = useAction(async (id: string) => {
    const { data } = await updateHubExtension({
      path: { id },
      throwOnError: true,
    })

    toast.success(`Updated ${data.name ?? data.id}.`)
  }, invalidate)
  const updateArchive = useAction(
    async (input: { extension: ExtensionView; file: File }) => {
      const { data } = await updateExtension({
        path: { id: input.extension.id },
        body: await archiveBody(input.file),
        throwOnError: true,
      })

      toast.success(`Updated ${data.name ?? data.id}.`)
    },
    invalidate,
  )
  const uninstall = useAction(async (extension: ExtensionView) => {
    await uninstallExtension({
      path: { id: extension.id },
      throwOnError: true,
    })
    toast.success(`Uninstalled ${extension.name ?? extension.id}.`)
    if (selectedId === extension.id) {
      setSelectedId(null)
    }
  }, invalidate)
  const reorder = useAction(async (ids: string[]) => {
    await reorderExtensions({ body: { ids }, throwOnError: true })
    toast.success("Extension load order saved.")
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
    updateFromHub.error ??
    updateArchive.error ??
    uninstall.error ??
    reorder.error

  return (
    <div className="flex flex-col gap-6">
      <Section title="Installed extensions" error={listError}>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extension-category-filter">Filter by category</Label>
          <SelectInput
            id="extension-category-filter"
            value={category}
            onChange={setCategory}
            className="w-48"
          >
            <SelectOption value="">All categories</SelectOption>
            <SelectOption value="extension">Extensions</SelectOption>
            <SelectOption value="language">Language packs</SelectOption>
          </SelectInput>
        </div>
        <DataTable
          rows={extensions.data ?? []}
          rowKey={(row) => row.id}
          empty="No extensions installed."
          columns={[
            {
              header: "Name",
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
              header: "Version",
              render: (row) => (
                <span className="flex items-center gap-2">
                  {row.version ?? "unknown"}
                  {row.update_available ? (
                    <Badge variant="outline">
                      update {row.update_available}
                    </Badge>
                  ) : null}
                </span>
              ),
            },
            {
              header: "Category",
              render: (row) => row.category ?? "unknown",
            },
            {
              header: "Status",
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
              header: "Order",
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
                  updateFromHub.isPending ||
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
                          aria-label={`${row.enabled ? "Disable" : "Enable"} ${name}`}
                          disabled={busy}
                          onClick={() => toggleEnabled.mutate(row)}
                        >
                          {row.enabled ? "Disable" : "Enable"}
                        </Button>
                        {row.update_available ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            aria-label={`Update ${name}`}
                            disabled={busy}
                            onClick={() => updateFromHub.mutate(row.id)}
                          >
                            Update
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
                      aria-label={`Settings ${name}`}
                      onClick={() => setSelectedId(row.id)}
                    >
                      Settings
                    </Button>
                    {canUpdate ? (
                      <>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          aria-label={`Move ${name} up`}
                          disabled={busy || index <= 0}
                          onClick={() => moveExtension(row.id, -1)}
                        >
                          Up
                        </Button>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          aria-label={`Move ${name} down`}
                          disabled={
                            busy || index < 0 || index >= ordered.length - 1
                          }
                          onClick={() => moveExtension(row.id, 1)}
                        >
                          Down
                        </Button>
                        <Button
                          type="button"
                          variant="destructive"
                          size="sm"
                          aria-label={`Uninstall ${name}`}
                          disabled={busy}
                          onClick={() => uninstall.mutate(row)}
                        >
                          Uninstall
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
          title="Import extension"
          error={importArchive.error ?? installFromUrl.error}
        >
          <div className="flex flex-col gap-4">
            <div className="flex flex-wrap items-end gap-3">
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="extension-import-file">Extension archive</Label>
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
                label="Archive checksum"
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
                {importArchive.isPending ? "Importing..." : "Import archive"}
              </Button>
            </div>
            <div className="flex flex-wrap items-end gap-3">
              <Field
                id="extension-install-url"
                label="Install URL"
                value={installUrl}
                onChange={setInstallUrl}
                placeholder="https://..."
              />
              <Field
                id="extension-install-checksum"
                label="URL checksum"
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
                  ? "Installing..."
                  : "Install from URL"}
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
              Close settings
            </Button>
          </div>
          <ExtensionSettingsPanel extension={selected} canUpdate={canUpdate} />
        </div>
      ) : null}
    </div>
  )
}
