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
import { useTranslation } from "@/lib/i18n"

/// Post-install recipes.
export function RecipesSettings() {
  const { t } = useTranslation()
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
      title={t("admin.platform.recipes")}
      error={recipes.error ?? createRecipeAction.error ?? removeRecipe.error}
    >
      <FormRow
        submit={t("admin.platform.createRecipe")}
        pending={createRecipeAction.isPending}
        onSubmit={() => createRecipeAction.mutate(undefined)}
      >
        <Field
          id="recipe-name"
          label={t("common.name")}
          value={recipeName}
          onChange={setRecipeName}
          required
        />
        <Field
          id="recipe-description"
          label={t("common.description")}
          value={recipeDescription}
          onChange={setRecipeDescription}
        />
        <Field
          id="recipe-script"
          label={t("admin.platform.script")}
          value={recipeScript}
          onChange={setRecipeScript}
          required
        />
      </FormRow>
      <DataTable
        rows={recipes.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          { header: t("common.name"), render: (row) => row.name },
          { header: t("common.description"), render: (row) => row.description },
          {
            header: "",
            render: (row) => (
              <Button
                variant="destructive"
                size="sm"
                disabled={removeRecipe.isPending}
                onClick={() => removeRecipe.mutate(row.id)}
              >
                {t("common.delete")}
              </Button>
            ),
          },
        ]}
      />
    </Section>
  )
}
