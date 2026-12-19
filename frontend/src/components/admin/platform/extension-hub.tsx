import { useState } from "react"
import { toast } from "sonner"
import {
  browseExtensionHub,
  type HubExtensionView,
  installHubExtension,
  searchExtensionHub,
  updateHubExtension,
} from "@/client"
import { Button } from "@/components/ui/button"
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
import { useTranslation } from "@/lib/i18n"
import { fetchExtensions } from "./extension-management"

/// Browse, search, install, and update extensions from the configured hub.
export function ExtensionHub({
  canUpdate,
  hubUrl,
}: {
  canUpdate: boolean
  hubUrl: string
}) {
  const { t } = useTranslation()
  const [search, setSearch] = useText()
  const [category, setCategory] = useState("")
  const [tag, setTag] = useText()
  const [applied, setApplied] = useState({ search: "", category: "", tag: "" })

  const configured = hubUrl.trim() !== ""
  const installed = useList(["admin", "extensions", ""], () =>
    fetchExtensions(""),
  )
  const installedIds = new Set(
    (installed.data ?? []).map((extension) => extension.id),
  )

  const query = {
    search: applied.search.trim() === "" ? undefined : applied.search.trim(),
    category: applied.category === "" ? undefined : applied.category,
    tag: applied.tag.trim() === "" ? undefined : applied.tag.trim(),
  }
  const hub = useList(
    ["admin", "extension-hub", applied.search, applied.category, applied.tag],
    async () => {
      const { data } =
        query.search !== undefined
          ? await searchExtensionHub({ query, throwOnError: true })
          : await browseExtensionHub({ query, throwOnError: true })

      return data?.data ?? []
    },
    configured,
  )

  const invalidate = [["admin", "extensions"]]
  const install = useAction(async (entry: HubExtensionView) => {
    const { data } = await installHubExtension({
      path: { id: entry.id },
      throwOnError: true,
    })

    toast.success(`Installed ${data.name ?? data.id}.`)
  }, invalidate)
  const update = useAction(async (entry: HubExtensionView) => {
    const { data } = await updateHubExtension({
      path: { id: entry.id },
      throwOnError: true,
    })

    toast.success(`Updated ${data.name ?? data.id}.`)
  }, invalidate)

  return (
    <Section
      title={t("admin.extensions.browseHub")}
      description={t("admin.extensions.browseHubDesc")}
      error={installed.error ?? hub.error ?? install.error ?? update.error}
    >
      {configured ? (
        <>
          <form
            className="flex flex-wrap items-end gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              setApplied({ search, category, tag })
            }}
          >
            <Field
              id="extension-hub-search"
              label={t("admin.extensions.searchHub")}
              value={search}
              onChange={setSearch}
            />
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="extension-hub-category">
                {t("admin.extensions.hubCategory")}
              </Label>
              <SelectInput
                id="extension-hub-category"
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
            <Field
              id="extension-hub-tag"
              label={t("admin.extensions.hubTag")}
              value={tag}
              onChange={setTag}
            />
            <Button type="submit" disabled={hub.isFetching}>
              {t("common.search")}
            </Button>
          </form>
          <DataTable
            rows={hub.data ?? []}
            rowKey={(row) => row.id}
            empty={
              hub.isPending
                ? t("admin.extensions.loadingHub")
                : t("admin.extensions.noHubExtensions")
            }
            columns={[
              {
                header: t("common.name"),
                render: (row) => (
                  <div className="flex flex-col">
                    <span className="font-medium">{row.name}</span>
                    <span className="text-xs text-muted-foreground">
                      {row.id}
                    </span>
                  </div>
                ),
              },
              { header: t("common.version"), render: (row) => row.version },
              {
                header: t("admin.extensions.category"),
                render: (row) => row.category,
              },
              {
                header: t("common.tags"),
                render: (row) => row.tags.join(", ") || t("common.none"),
              },
              {
                header: "",
                render: (row) =>
                  installedIds.has(row.id) ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      aria-label={t("admin.extensions.updateFromHub", {
                        name: row.name,
                      })}
                      disabled={!canUpdate || update.isPending}
                      onClick={() => update.mutate(row)}
                    >
                      {t("admin.extensions.update")}
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      aria-label={t("admin.extensions.installFromHub", {
                        name: row.name,
                      })}
                      disabled={!canUpdate || install.isPending}
                      onClick={() => install.mutate(row)}
                    >
                      {t("admin.extensions.install")}
                    </Button>
                  ),
              },
            ]}
          />
        </>
      ) : (
        <p className="text-sm text-muted-foreground">
          {t("admin.extensions.configureHub")}
        </p>
      )}
    </Section>
  )
}
