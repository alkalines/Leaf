import { createRecipe, deleteRecipe, listRecipes } from "@/client"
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

/// Post-install recipes.
export function RecipesSettings() {
  const recipes = useList(["platform", "recipes"], async () => {
    const { data } = await listRecipes({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [["platform", "recipes"]]
  const removeRecipe = useAction(
    (id: string) => deleteRecipe({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [recipeName, setRecipeName] = useText()
  const [recipeScript, setRecipeScript] = useText()
  const [recipeDescription, setRecipeDescription] = useText()
  const createRecipeAction = useAction(async () => {
    await createRecipe({
      body: {
        name: recipeName,
        script: recipeScript,
        description: recipeDescription,
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <Section
      title="Recipes"
      error={recipes.error ?? createRecipeAction.error ?? removeRecipe.error}
    >
      <FormRow
        submit="Create recipe"
        pending={createRecipeAction.isPending}
        onSubmit={() => createRecipeAction.mutate(undefined)}
      >
        <Field
          id="recipe-name"
          label="Name"
          value={recipeName}
          onChange={setRecipeName}
          required
        />
        <Field
          id="recipe-description"
          label="Description"
          value={recipeDescription}
          onChange={setRecipeDescription}
        />
        <Field
          id="recipe-script"
          label="Script"
          value={recipeScript}
          onChange={setRecipeScript}
          required
        />
      </FormRow>
      <DataTable
        rows={recipes.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          { header: "Name", render: (row) => row.name },
          { header: "Description", render: (row) => row.description },
          {
            header: "",
            render: (row) => (
              <Button
                variant="destructive"
                size="sm"
                disabled={removeRecipe.isPending}
                onClick={() => removeRecipe.mutate(row.id)}
              >
                Delete
              </Button>
            ),
          },
        ]}
      />
    </Section>
  )
}
