import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import { createRecipe, deleteRecipe, type RecipeView } from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"

const recipesKey = ["platform", "recipes"] as const

type RecipeDraft = {
  name: string
  description: string
  script: string
}

const emptyDraft: RecipeDraft = {
  name: "",
  description: "",
  script: "",
}

/// Post-install recipes.
export function RecipesSettings() {
  const queryClient = useQueryClient()
  const {
    open: creating,
    setOpen: setCreating,
    draft,
    setDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyDraft)
  const [deleting, setDeleting] = useState<RecipeView | null>(null)

  const create = useMutation({
    mutationFn: async () => {
      await createRecipe({
        body: {
          name: draft.name,
          script: draft.script,
          description: draft.description,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      closeSheet()
      void queryClient.invalidateQueries({ queryKey: recipesKey })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await deleteRecipe({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeleting(null)
      void queryClient.invalidateQueries({ queryKey: recipesKey })
    },
  })

  const failure = create.error ?? remove.error

  const columns = useMemo<ColumnDef<DataGridFeatures, RecipeView>[]>(
    () =>
      tableColumns<RecipeView>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
          minSize: 160,
        },
        {
          id: "description",
          title: "Description",
          cell: (row) => row.description,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Recipes"
        description="Post-install scripts available to servers."
        columns={columns}
        getRowId={(recipe) => recipe.id}
        getRowLabel={(recipe) => recipe.name}
        queryKey={recipesKey}
        query={(request) => fetchPage<RecipeView>("/api/v1/recipes", request)}
        searchPlaceholder="Search recipes…"
        rowActions={(recipe) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: remove.isPending,
              onSelect: () => setDeleting(recipe),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add recipe",
            icon: Plus,
            onClick: () => {
              openSheet()
            },
          },
        ]}
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add recipe"
        description="Register a post-install script."
        submitLabel="Create recipe"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
      >
        <Field id="recipe-name" label="Name">
          <Input
            id="recipe-name"
            required
            value={draft.name}
            onChange={(event) =>
              setDraft({ ...draft, name: event.target.value })
            }
          />
        </Field>
        <Field id="recipe-description" label="Description">
          <Input
            id="recipe-description"
            value={draft.description}
            onChange={(event) =>
              setDraft({ ...draft, description: event.target.value })
            }
          />
        </Field>
        <Field id="recipe-script" label="Script">
          <Input
            id="recipe-script"
            required
            value={draft.script}
            onChange={(event) =>
              setDraft({ ...draft, script: event.target.value })
            }
          />
        </Field>
      </FormSheet>

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete recipe"
        description={
          <>Delete {deleting?.name}? Servers using it lose the recipe.</>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) remove.mutate(deleting.id)
        }}
      />
    </div>
  )
}
