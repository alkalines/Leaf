import type { ColumnDef } from "@tanstack/react-table"
import {
  Download,
  FileUp,
  Link,
  ListTree,
  Plus,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  type CatalogEntryView,
  checkEggUpdate,
  createEgg,
  createEggVariable,
  deleteEgg,
  deleteEggVariable,
  type EggDocumentRequest,
  type EggDocumentView,
  type EggView,
  exportEgg,
  importEgg,
  importEggFromCatalogOrUrl,
  refreshEggCatalog,
  type VariableView,
} from "@/client"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import { Surface } from "@/components/interface/primitives"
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
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useAction } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"

type EggDraft = {
  name: string
  identifier: string
  author: string
  description: string
  images: string[]
  startups: string[]
  updateUrl: string
  features: string[]
  tags: string[]
}

const emptyEggDraft: EggDraft = {
  name: "",
  identifier: "",
  author: "",
  description: "",
  images: [],
  startups: [],
  updateUrl: "",
  features: [],
  tags: [],
}

type VariableDraft = {
  name: string
  envVariable: string
  defaultValue: string
  rules: string[]
}

const emptyVariableDraft: VariableDraft = {
  name: "",
  envVariable: "",
  defaultValue: "",
  rules: [],
}

/// Egg templates, their variables, document import and export, and the
/// cached catalog.
export function EggsScreen() {
  const account = useSession().data
  const canCreate = account ? hasPermission(account, "egg create") : false
  const canUpdate = account ? hasPermission(account, "egg update") : false
  const canDelete = account ? hasPermission(account, "egg delete") : false

  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<EggDraft>(emptyEggDraft)
  const [selectedEgg, setSelectedEgg] = useState<EggView | null>(null)
  const [addingVariable, setAddingVariable] = useState(false)
  const [variableDraft, setVariableDraft] =
    useState<VariableDraft>(emptyVariableDraft)
  const [importUrlOpen, setImportUrlOpen] = useState(false)
  const [importUrl, setImportUrl] = useState("")
  const [importDocumentOpen, setImportDocumentOpen] = useState(false)
  const [importDocument, setImportDocument] = useState("")
  const [deletingEgg, setDeletingEgg] = useState<EggView | null>(null)
  const [deletingVariable, setDeletingVariable] = useState<VariableView | null>(
    null,
  )
  const [exported, setExported] = useState<{
    egg: EggView
    document: EggDocumentView
  } | null>(null)

  const invalidateEggs = [["admin", "eggs"]]
  const variableKey = ["admin", "eggs", selectedEgg?.id ?? "", "variables"]

  const create = useAction(async (input: EggDraft) => {
    await createEgg({
      body: {
        name: input.name,
        identifier: input.identifier,
        author: input.author,
        description: input.description,
        docker_images: input.images,
        startup_commands: input.startups,
        features: input.features,
        tags: input.tags,
        update_url: input.updateUrl.trim() === "" ? null : input.updateUrl,
      },
      throwOnError: true,
    })
  }, invalidateEggs)
  const remove = useAction(
    (id: string) => deleteEgg({ path: { id }, throwOnError: true }),
    invalidateEggs,
  )
  const checkUpdate = useAction(async (egg: EggView) => {
    const { data } = await checkEggUpdate({
      path: { id: egg.id },
      throwOnError: true,
    })
    toast.success(
      data.available && data.version
        ? `Update ${data.version} available.`
        : `No update available for ${egg.name}.`,
    )
  }, invalidateEggs)
  const exportEggAction = useAction(async (egg: EggView) => {
    const { data } = await exportEgg({
      path: { id: egg.id },
      query: { format: "json" },
      throwOnError: true,
    })
    setExported({ egg, document: data })
  }, [])
  const importFromUrl = useAction(
    async (url: string) => {
      await importEggFromCatalogOrUrl({
        body: {
          identifier: null,
          url: url.trim() === "" ? null : url.trim(),
        },
        throwOnError: true,
      })
    },
    [...invalidateEggs, ["admin", "egg-catalog"]],
  )
  const importCatalogEntry = useAction(
    (identifierValue: string) =>
      importEggFromCatalogOrUrl({
        body: { identifier: identifierValue, url: null },
        throwOnError: true,
      }),
    [...invalidateEggs, ["admin", "egg-catalog"]],
  )
  const importDocumentAction = useAction(async (document: string) => {
    const parsed = JSON.parse(document) as EggDocumentRequest
    await importEgg({ body: parsed, throwOnError: true })
  }, invalidateEggs)
  const refreshCatalog = useAction(
    () => refreshEggCatalog({ throwOnError: true }),
    [["admin", "egg-catalog"]],
  )
  const createVariable = useAction(
    async (input: VariableDraft) => {
      if (selectedEgg === null) {
        return
      }
      await createEggVariable({
        path: { id: selectedEgg.id },
        body: {
          name: input.name,
          env_variable: input.envVariable,
          default_value: input.defaultValue,
          rules: input.rules,
        },
        throwOnError: true,
      })
    },
    [variableKey],
  )
  const removeVariable = useAction(
    (variableId: string) => {
      if (selectedEgg === null) {
        return Promise.resolve()
      }
      return deleteEggVariable({
        path: { id: selectedEgg.id, variable_id: variableId },
        throwOnError: true,
      })
    },
    [variableKey],
  )

  const eggColumns = useMemo<ColumnDef<DataGridFeatures, EggView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "identifier",
        id: "identifier",
        header: ({ column }) => (
          <DataGridColumnHeader title="Identifier" column={column} visibility />
        ),
        cell: ({ row }) => row.original.identifier,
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
        id: "images",
        header: ({ column }) => (
          <DataGridColumnHeader title="Images" column={column} visibility />
        ),
        cell: ({ row }) => row.original.docker_images.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "update",
        header: ({ column }) => (
          <DataGridColumnHeader title="Update" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.update_available ? (
            <Badge variant="outline">
              update {row.original.update_available}
            </Badge>
          ) : (
            "current"
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const variableColumns = useMemo<ColumnDef<DataGridFeatures, VariableView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "env_variable",
        id: "env_variable",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Environment"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.env_variable,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "default_value",
        id: "default_value",
        header: ({ column }) => (
          <DataGridColumnHeader title="Default" column={column} visibility />
        ),
        cell: ({ row }) => row.original.default_value,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "rules",
        header: ({ column }) => (
          <DataGridColumnHeader title="Rules" column={column} visibility />
        ),
        cell: ({ row }) => row.original.rules.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const catalogColumns = useMemo<
    ColumnDef<DataGridFeatures, CatalogEntryView>[]
  >(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "identifier",
        id: "identifier",
        header: ({ column }) => (
          <DataGridColumnHeader title="Identifier" column={column} visibility />
        ),
        cell: ({ row }) => row.original.identifier,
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
        id: "tags",
        header: ({ column }) => (
          <DataGridColumnHeader title="Tags" column={column} visibility />
        ),
        cell: ({ row }) => row.original.tags.join(", "),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const failure =
    checkUpdate.error ??
    exportEggAction.error ??
    importCatalogEntry.error ??
    refreshCatalog.error

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Eggs"
        description="Game templates, variables, document import and export, and the cached catalog."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Eggs"
        columns={eggColumns}
        getRowId={(egg) => egg.id}
        getRowLabel={(egg) => egg.name}
        queryKey={["admin", "eggs"]}
        query={(request) => fetchPage<EggView>("/api/v1/eggs", request)}
        searchPlaceholder="Search eggs…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "identifier", label: "Identifier", type: "text" },
        ]}
        actions={
          canCreate
            ? [
                {
                  label: "Create egg",
                  icon: Plus,
                  onClick: () => {
                    setDraft(emptyEggDraft)
                    setCreating(true)
                  },
                },
                {
                  label: "Import document",
                  icon: FileUp,
                  onClick: () => {
                    setImportDocument("")
                    setImportDocumentOpen(true)
                  },
                },
              ]
            : []
        }
        rowActions={(egg) => {
          const actions: RowAction[] = [
            {
              label: "Variables",
              icon: ListTree,
              onSelect: () => setSelectedEgg(egg),
            },
          ]
          if (canUpdate) {
            actions.push({
              label: "Check update",
              icon: RefreshCw,
              disabled: checkUpdate.isPending,
              onSelect: () => checkUpdate.mutate(egg),
            })
            actions.push({
              label: "Export",
              icon: Download,
              disabled: exportEggAction.isPending,
              onSelect: () => exportEggAction.mutate(egg),
            })
          }
          if (canDelete) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingEgg(egg),
            })
          }
          return actions
        }}
      />

      {exported ? (
        <Surface className="flex flex-col gap-3 p-4">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-sm font-medium">
              Exported {exported.egg.name} ({exported.egg.identifier})
            </h2>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setExported(null)}
            >
              <X className="size-4" />
              Close
            </Button>
          </div>
          <pre className="max-h-96 overflow-auto rounded-lg border bg-muted p-3 text-xs whitespace-pre-wrap">
            {JSON.stringify(exported.document, null, 2)}
          </pre>
        </Surface>
      ) : null}

      {selectedEgg ? (
        <ResourceTable
          title={`Variables — ${selectedEgg.name}`}
          description="Variables exposed to servers using the selected egg."
          columns={variableColumns}
          getRowId={(variable) => variable.id}
          getRowLabel={(variable) => variable.name}
          queryKey={variableKey}
          query={(request) =>
            fetchPage<VariableView>(
              `/api/v1/eggs/${selectedEgg.id}/variables`,
              request,
            )
          }
          searchPlaceholder="Search variables…"
          filters={[{ key: "name", label: "Name", type: "text" }]}
          actions={[
            ...(canUpdate
              ? [
                  {
                    label: "Add variable",
                    icon: Plus,
                    onClick: () => {
                      setVariableDraft(emptyVariableDraft)
                      setAddingVariable(true)
                    },
                  },
                ]
              : []),
            {
              label: "Close",
              icon: X,
              onClick: () => setSelectedEgg(null),
            },
          ]}
          showRowActions={canUpdate}
          rowActions={(variable) => [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeVariable.isPending,
              onSelect: () => setDeletingVariable(variable),
            },
          ]}
        />
      ) : null}

      <ResourceTable
        title="Egg catalog"
        description="Search the cached catalog, refresh it, or import an egg by identifier or URL."
        columns={catalogColumns}
        getRowId={(entry) => entry.identifier}
        getRowLabel={(entry) => entry.name}
        queryKey={["admin", "egg-catalog"]}
        query={(request) =>
          fetchPage<CatalogEntryView>("/api/v1/egg-catalog", request)
        }
        searchPlaceholder="Search catalog…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "identifier", label: "Identifier", type: "text" },
        ]}
        actions={[
          ...(canUpdate
            ? [
                {
                  label: "Refresh catalog",
                  icon: RefreshCw,
                  disabled: refreshCatalog.isPending,
                  onClick: () => refreshCatalog.mutate(undefined),
                },
              ]
            : []),
          ...(canCreate
            ? [
                {
                  label: "Import from URL",
                  icon: Link,
                  onClick: () => {
                    setImportUrl("")
                    setImportUrlOpen(true)
                  },
                },
              ]
            : []),
        ]}
        showRowActions={canCreate}
        rowActions={(entry) => [
          {
            label: "Import",
            icon: Download,
            disabled: importCatalogEntry.isPending,
            onSelect: () => importCatalogEntry.mutate(entry.identifier),
          },
        ]}
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create egg"
        description="Define a game template and its runtime commands."
        submitLabel="Create egg"
        pending={create.isPending}
        error={create.error}
        onSubmit={() =>
          create.mutate(draft, {
            onSuccess: () => {
              setCreating(false)
              setDraft(emptyEggDraft)
            },
          })
        }
      >
        <Field
          id="egg-name"
          label="Name"
          value={draft.name}
          onChange={(name) => setDraft({ ...draft, name })}
          required
        />
        <Field
          id="egg-identifier"
          label="Identifier"
          value={draft.identifier}
          onChange={(identifier) => setDraft({ ...draft, identifier })}
        />
        <Field
          id="egg-author"
          label="Author"
          value={draft.author}
          onChange={(author) => setDraft({ ...draft, author })}
        />
        <Field
          id="egg-description"
          label="Description"
          value={draft.description}
          onChange={(description) => setDraft({ ...draft, description })}
        />
        <MultiValueInput
          id="egg-images"
          label="Docker images"
          value={draft.images}
          onChange={(images) => setDraft({ ...draft, images })}
          placeholder="Add image…"
          required
        />
        <MultiValueInput
          id="egg-startups"
          label="Startup commands"
          value={draft.startups}
          onChange={(startups) => setDraft({ ...draft, startups })}
          placeholder="Add command…"
          required
        />
        <Field
          id="egg-update-url"
          label="Update URL"
          value={draft.updateUrl}
          onChange={(updateUrl) => setDraft({ ...draft, updateUrl })}
        />
        <MultiValueInput
          id="egg-features"
          label="Features"
          value={draft.features}
          onChange={(features) => setDraft({ ...draft, features })}
          placeholder="Add feature…"
        />
        <MultiValueInput
          id="egg-tags"
          label="Tags"
          value={draft.tags}
          onChange={(tags) => setDraft({ ...draft, tags })}
          placeholder="Add tag…"
        />
      </FormSheet>

      <FormSheet
        open={addingVariable}
        onOpenChange={setAddingVariable}
        title="Add variable"
        description="Expose a variable to servers using this egg."
        submitLabel="Add variable"
        pending={createVariable.isPending}
        error={createVariable.error}
        onSubmit={() =>
          createVariable.mutate(variableDraft, {
            onSuccess: () => {
              setAddingVariable(false)
              setVariableDraft(emptyVariableDraft)
            },
          })
        }
      >
        <Field
          id="variable-name"
          label="Name"
          value={variableDraft.name}
          onChange={(name) => setVariableDraft({ ...variableDraft, name })}
          required
        />
        <Field
          id="variable-env"
          label="Environment name"
          value={variableDraft.envVariable}
          onChange={(envVariable) =>
            setVariableDraft({ ...variableDraft, envVariable })
          }
          required
        />
        <Field
          id="variable-default"
          label="Default value"
          value={variableDraft.defaultValue}
          onChange={(defaultValue) =>
            setVariableDraft({ ...variableDraft, defaultValue })
          }
        />
        <MultiValueInput
          id="variable-rules"
          label="Rules"
          value={variableDraft.rules}
          onChange={(rules) => setVariableDraft({ ...variableDraft, rules })}
          placeholder="Add rule…"
        />
      </FormSheet>

      <FormSheet
        open={importUrlOpen}
        onOpenChange={setImportUrlOpen}
        title="Import from URL"
        description="Download an egg document from a URL."
        submitLabel="Import from URL"
        pending={importFromUrl.isPending}
        error={importFromUrl.error}
        onSubmit={() =>
          importFromUrl.mutate(importUrl, {
            onSuccess: () => {
              setImportUrlOpen(false)
              setImportUrl("")
            },
          })
        }
      >
        <Field
          id="egg-import-url"
          label="Document URL"
          value={importUrl}
          onChange={setImportUrl}
          required
        />
      </FormSheet>

      <FormSheet
        open={importDocumentOpen}
        onOpenChange={setImportDocumentOpen}
        title="Import egg document"
        description="Paste a portable egg document as JSON."
        submitLabel="Import document"
        pending={importDocumentAction.isPending}
        error={importDocumentAction.error}
        onSubmit={() =>
          importDocumentAction.mutate(importDocument, {
            onSuccess: () => {
              setImportDocumentOpen(false)
              setImportDocument("")
            },
          })
        }
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="egg-document">Egg document</Label>
          <Textarea
            id="egg-document"
            aria-label="Egg document"
            rows={10}
            value={importDocument}
            onChange={(event) => setImportDocument(event.target.value)}
          />
        </div>
      </FormSheet>

      <AlertDialog
        open={deletingEgg !== null}
        onOpenChange={(open) => !open && setDeletingEgg(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete egg</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingEgg?.name}? Servers already using it keep their
              current configuration.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deletingEgg) {
                  const id = deletingEgg.id
                  remove.mutate(id, {
                    onSuccess: () => {
                      setDeletingEgg(null)
                      if (selectedEgg?.id === id) {
                        setSelectedEgg(null)
                      }
                    },
                  })
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingVariable !== null}
        onOpenChange={(open) => !open && setDeletingVariable(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete variable</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingVariable?.name}? Servers using the egg lose this
              variable.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeVariable.isPending}
              onClick={() => {
                if (deletingVariable) {
                  removeVariable.mutate(deletingVariable.id, {
                    onSuccess: () => setDeletingVariable(null),
                  })
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
