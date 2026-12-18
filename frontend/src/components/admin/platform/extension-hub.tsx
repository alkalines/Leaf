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
import { fetchExtensions } from "./extension-management"

/// Browse, search, install, and update extensions from the configured hub.
export function ExtensionHub({
  canUpdate,
  hubUrl,
}: {
  canUpdate: boolean
  hubUrl: string
}) {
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

      return data ?? []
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
      title="Browse hub"
      description="Browse and install extensions from the configured hub."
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
              label="Search hub"
              value={search}
              onChange={setSearch}
            />
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="extension-hub-category">Hub category</Label>
              <SelectInput
                id="extension-hub-category"
                value={category}
                onChange={setCategory}
                className="w-48"
              >
                <SelectOption value="">All categories</SelectOption>
                <SelectOption value="extension">Extensions</SelectOption>
                <SelectOption value="language">Language packs</SelectOption>
              </SelectInput>
            </div>
            <Field
              id="extension-hub-tag"
              label="Hub tag"
              value={tag}
              onChange={setTag}
            />
            <Button type="submit" disabled={hub.isFetching}>
              Search
            </Button>
          </form>
          <DataTable
            rows={hub.data ?? []}
            rowKey={(row) => row.id}
            empty={
              hub.isPending ? "Loading hub..." : "No hub extensions found."
            }
            columns={[
              {
                header: "Name",
                render: (row) => (
                  <div className="flex flex-col">
                    <span className="font-medium">{row.name}</span>
                    <span className="text-xs text-muted-foreground">
                      {row.id}
                    </span>
                  </div>
                ),
              },
              { header: "Version", render: (row) => row.version },
              { header: "Category", render: (row) => row.category },
              {
                header: "Tags",
                render: (row) => row.tags.join(", ") || "none",
              },
              {
                header: "",
                render: (row) =>
                  installedIds.has(row.id) ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      aria-label={`Update ${row.name} from hub`}
                      disabled={!canUpdate || update.isPending}
                      onClick={() => update.mutate(row)}
                    >
                      Update
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      aria-label={`Install ${row.name} from hub`}
                      disabled={!canUpdate || install.isPending}
                      onClick={() => install.mutate(row)}
                    >
                      Install
                    </Button>
                  ),
              },
            ]}
          />
        </>
      ) : (
        <p className="text-sm text-muted-foreground">
          Configure a hub URL to browse the extension hub.
        </p>
      )}
    </Section>
  )
}
