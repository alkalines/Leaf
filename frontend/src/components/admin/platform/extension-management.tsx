import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import {
  ArrowDown,
  ArrowUp,
  FileUp,
  Link,
  Power,
  PowerOff,
  RefreshCw,
  Settings as SettingsIcon,
  Trash2,
  X,
} from "lucide-react"
import { useMemo, useRef, useState } from "react"
import { toast } from "sonner"
import {
  disableExtension,
  type ExtensionView,
  enableExtension,
  getExtensionSettings,
  importExtension,
  installExtension,
  reorderExtensions,
  saveExtensionSettings,
  uninstallExtension,
  updateExtension,
  updateExtensionFromSource,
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
import { Badge, extensionStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction, useList } from "@/features/admin/kit"
import { fetchAllPages, fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { toApiError } from "@/lib/api"
import { ErrorAlert } from "../common"
import { ExtensionSettingsForm } from "./extension-settings-form"

/// Every discovered extension, optionally filtered by category.
export async function fetchExtensions(category = ""): Promise<ExtensionView[]> {
  return fetchAllPages<ExtensionView>("/api/v1/extensions", {
    perPage: 200,
    filters: category === "" ? undefined : { category },
  })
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
      <ErrorAlert error={form.error} />
      {form.data ? (
        <ExtensionSettingsForm
          extensionName={extension.name ?? extension.id}
          fields={form.data.fields.map((field) => ({
            ...field,
            default: field.default ?? null,
          }))}
          disabled={!canUpdate}
          saving={save.isPending}
          error={save.error ? String(toApiError(save.error).message) : null}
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
  const [importOpen, setImportOpen] = useState(false)
  const [importFile, setImportFile] = useState<File | null>(null)
  const [importChecksum, setImportChecksum] = useState("")
  const [importError, setImportError] = useState<string | null>(null)
  const [installOpen, setInstallOpen] = useState(false)
  const [installUrl, setInstallUrl] = useState("")
  const [installChecksum, setInstallChecksum] = useState("")
  const [installError, setInstallError] = useState<string | null>(null)
  const [selected, setSelected] = useState<ExtensionView | null>(null)
  const [uninstalling, setUninstalling] = useState<ExtensionView | null>(null)
  const [archiveTarget, setArchiveTarget] = useState<ExtensionView | null>(null)
  const archiveInput = useRef<HTMLInputElement>(null)

  const ordered = useList(["admin", "extensions", "order"], () =>
    fetchExtensions(""),
  )
  const orderedList = ordered.data ?? []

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
    const name = extension.name ?? extension.id
    if (extension.enabled) {
      await disableExtension({
        path: { id: extension.id },
        throwOnError: true,
      })
      toast.success(`Disabled ${name}.`)
    } else {
      await enableExtension({
        path: { id: extension.id },
        throwOnError: true,
      })
      toast.success(`Enabled ${name}.`)
    }
  }, invalidate)
  const updateFromSource = useAction(async (id: string) => {
    const { data } = await updateExtensionFromSource({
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
    if (selected?.id === extension.id) {
      setSelected(null)
    }
  }, invalidate)
  const reorder = useAction(async (ids: string[]) => {
    await reorderExtensions({ body: { ids }, throwOnError: true })
    toast.success("Extension load order saved.")
  }, invalidate)

  function moveExtension(id: string, offset: number) {
    const ids = orderedList.map((extension) => extension.id)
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

  const columns = useMemo<ColumnDef<DataGridFeatures, ExtensionView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex flex-col">
            <span className="font-medium">
              {row.original.name ?? row.original.id}
            </span>
            <span className="text-xs text-muted-foreground">
              {row.original.id}
            </span>
          </div>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        id: "version",
        header: ({ column }) => (
          <DataGridColumnHeader title="Version" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="flex items-center gap-2">
            {row.original.version ?? "unknown"}
            {row.original.update_available ? (
              <Badge variant="outline">
                update {row.original.update_available}
              </Badge>
            ) : null}
          </span>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "category",
        header: ({ column }) => (
          <DataGridColumnHeader title="Category" column={column} visibility />
        ),
        cell: ({ row }) => row.original.category ?? "unknown",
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
          <div className="flex flex-col gap-1">
            <Badge variant={extensionStatusTone(row.original.status.state)}>
              {row.original.status.state}
            </Badge>
            {row.original.status.message ? (
              <span className="text-xs text-destructive">
                {row.original.status.message}
              </span>
            ) : null}
          </div>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "load_order",
        id: "load_order",
        header: ({ column }) => (
          <DataGridColumnHeader title="Order" column={column} visibility />
        ),
        cell: ({ row }) => row.original.load_order,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const listError =
    toggleEnabled.error ??
    updateFromSource.error ??
    updateArchive.error ??
    uninstall.error ??
    reorder.error

  return (
    <div className="flex flex-col gap-6">
      <input
        ref={archiveInput}
        type="file"
        className="sr-only"
        aria-label="Update extension from archive"
        accept=".zip,application/zip"
        onChange={(event) => {
          const file = event.target.files?.[0]
          if (file && archiveTarget) {
            updateArchive.mutate({ extension: archiveTarget, file })
          }
          setArchiveTarget(null)
          event.target.value = ""
        }}
      />

      <ErrorAlert error={listError} />

      <ResourceTable
        title="Installed extensions"
        columns={columns}
        getRowId={(extension) => extension.id}
        getRowLabel={(extension) => extension.name ?? extension.id}
        queryKey={["admin", "extensions"]}
        query={(request) =>
          fetchPage<ExtensionView>("/api/v1/extensions", request)
        }
        searchPlaceholder="Search installed extensions…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          {
            key: "category",
            label: "Category",
            type: "select",
            options: [
              { value: "extension", label: "Extensions" },
              { value: "language", label: "Language packs" },
            ],
          },
        ]}
        actions={
          canUpdate
            ? [
                {
                  label: "Import archive",
                  icon: FileUp,
                  onClick: () => {
                    setImportFile(null)
                    setImportChecksum("")
                    setImportError(null)
                    setImportOpen(true)
                  },
                },
                {
                  label: "Install from URL",
                  icon: Link,
                  onClick: () => {
                    setInstallUrl("")
                    setInstallChecksum("")
                    setInstallError(null)
                    setInstallOpen(true)
                  },
                },
              ]
            : []
        }
        rowActions={(row) => {
          const index = orderedList.findIndex(
            (extension) => extension.id === row.id,
          )
          const busy =
            toggleEnabled.isPending ||
            updateFromSource.isPending ||
            updateArchive.isPending ||
            uninstall.isPending ||
            reorder.isPending
          const actions: RowAction[] = []
          if (canUpdate) {
            actions.push({
              label: row.enabled ? "Disable" : "Enable",
              icon: row.enabled ? PowerOff : Power,
              disabled: busy,
              onSelect: () => toggleEnabled.mutate(row),
            })
            if (row.update_available) {
              actions.push({
                label: "Update",
                icon: RefreshCw,
                disabled: busy,
                onSelect: () => updateFromSource.mutate(row.id),
              })
            }
            actions.push({
              label: "Update archive",
              icon: FileUp,
              disabled: busy,
              onSelect: () => {
                setArchiveTarget(row)
                archiveInput.current?.click()
              },
            })
          }
          actions.push({
            label: "Settings",
            icon: SettingsIcon,
            onSelect: () => setSelected(row),
          })
          if (canUpdate) {
            actions.push({
              label: "Move up",
              icon: ArrowUp,
              disabled: busy || index <= 0,
              onSelect: () => moveExtension(row.id, -1),
            })
            actions.push({
              label: "Move down",
              icon: ArrowDown,
              disabled: busy || index < 0 || index >= orderedList.length - 1,
              onSelect: () => moveExtension(row.id, 1),
            })
            actions.push({
              label: "Uninstall",
              icon: Trash2,
              destructive: true,
              disabled: busy,
              onSelect: () => setUninstalling(row),
            })
          }
          return actions
        }}
      />
      {selected ? (
        <div className="flex flex-col gap-3">
          <div className="flex justify-end">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setSelected(null)}
            >
              <X className="size-4" />
              Close settings
            </Button>
          </div>
          <ExtensionSettingsPanel extension={selected} canUpdate={canUpdate} />
        </div>
      ) : null}

      <FormSheet
        open={importOpen}
        onOpenChange={setImportOpen}
        title="Import extension"
        description="Upload an extension archive."
        submitLabel="Import archive"
        pending={importArchive.isPending}
        error={importArchive.error ?? importError}
        onSubmit={() => {
          if (!importFile) {
            setImportError("Choose an extension archive.")
            return
          }
          setImportError(null)
          importArchive.mutate(
            { file: importFile, checksum: importChecksum },
            {
              onSuccess: () => {
                setImportOpen(false)
                setImportFile(null)
                setImportChecksum("")
              },
            },
          )
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extension-import-file">Extension archive</Label>
          <Input
            id="extension-import-file"
            type="file"
            accept=".zip,application/zip"
            onChange={(event) => setImportFile(event.target.files?.[0] ?? null)}
          />
        </div>
        <Field
          id="extension-import-checksum"
          label="Archive checksum"
          value={importChecksum}
          onChange={setImportChecksum}
          placeholder="SHA-256"
        />
      </FormSheet>

      <FormSheet
        open={installOpen}
        onOpenChange={setInstallOpen}
        title="Install from URL"
        description="Download and install an extension archive from a URL."
        submitLabel="Install from URL"
        pending={installFromUrl.isPending}
        error={installFromUrl.error ?? installError}
        onSubmit={() => {
          if (installUrl.trim() === "") {
            setInstallError("Enter an extension archive URL.")
            return
          }
          setInstallError(null)
          installFromUrl.mutate(
            { url: installUrl, checksum: installChecksum },
            {
              onSuccess: () => {
                setInstallOpen(false)
                setInstallUrl("")
                setInstallChecksum("")
              },
            },
          )
        }}
      >
        <Field
          id="extension-install-url"
          label="Install URL"
          value={installUrl}
          onChange={setInstallUrl}
          placeholder="https://..."
          required
        />
        <Field
          id="extension-install-checksum"
          label="URL checksum"
          value={installChecksum}
          onChange={setInstallChecksum}
          placeholder="SHA-256"
        />
      </FormSheet>

      <AlertDialog
        open={uninstalling !== null}
        onOpenChange={(open) => !open && setUninstalling(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Uninstall extension</AlertDialogTitle>
            <AlertDialogDescription>
              Uninstall {uninstalling?.name ?? uninstalling?.id}? Its settings
              and files are removed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={uninstall.isPending}
              onClick={() => {
                if (uninstalling) {
                  uninstall.mutate(uninstalling, {
                    onSuccess: () => setUninstalling(null),
                  })
                }
              }}
            >
              Uninstall
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
