import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import { createRecipe, deleteRecipe, type RecipeView } from "@/client"
import { ErrorAlert } from "@/components/admin/common"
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
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"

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
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<RecipeDraft>(emptyDraft)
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
      setCreating(false)
      setDraft(emptyDraft)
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
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "description",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Description"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.description,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.name}
            actions={[
              {
                label: "Delete",
                destructive: true,
                disabled: remove.isPending,
                onSelect: () => setDeleting(row.original),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [remove.isPending],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Recipes"
        description="Post-install scripts available to servers."
        columns={columns}
        getRowId={(recipe) => recipe.id}
        queryKey={recipesKey}
        query={(request) => fetchPage<RecipeView>("/api/v1/recipes", request)}
        searchPlaceholder="Search recipes…"
        actions={
          <Button
            onClick={() => {
              setDraft(emptyDraft)
              setCreating(true)
            }}
          >
            Add recipe
          </Button>
        }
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="recipe-name">Name</Label>
          <Input
            id="recipe-name"
            required
            value={draft.name}
            onChange={(event) =>
              setDraft({ ...draft, name: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="recipe-description">Description</Label>
          <Input
            id="recipe-description"
            value={draft.description}
            onChange={(event) =>
              setDraft({ ...draft, description: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="recipe-script">Script</Label>
          <Input
            id="recipe-script"
            required
            value={draft.script}
            onChange={(event) =>
              setDraft({ ...draft, script: event.target.value })
            }
          />
        </div>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete recipe</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? Servers using it lose the recipe.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) remove.mutate(deleting.id)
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
