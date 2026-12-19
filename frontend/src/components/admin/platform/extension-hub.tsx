import type { ColumnDef } from "@tanstack/react-table"
import { Download, RefreshCw, Store } from "lucide-react"
import { useMemo } from "react"
import { toast } from "sonner"
import {
  type HubExtensionView,
  installHubExtension,
  updateHubExtension,
} from "@/client"
import { EmptyState } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { useAction, useList } from "@/features/admin/kit"
import { fetchPage, type PageRequest } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { ErrorAlert } from "../common"
import { fetchExtensions } from "./extension-management"

function hubFilters(request: PageRequest): Record<string, string> {
  const filters: Record<string, string> = {}
  for (const rule of request.filter?.rules ?? []) {
    const value = rule.value.trim()
    if ((rule.field === "category" || rule.field === "tag") && value !== "") {
      filters[rule.field] = value
    }
  }
  return filters
}

/// Browse, search, install, and update extensions from the configured hub.
export function ExtensionHub({
  canUpdate,
  hubUrl,
}: {
  canUpdate: boolean
  hubUrl: string
}) {
  const configured = hubUrl.trim() !== ""
  const installed = useList(
    ["admin", "extensions", "hub-installed"],
    () => fetchExtensions(""),
    configured,
  )
  const installedIds = new Set(
    (installed.data ?? []).map((extension) => extension.id),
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

  const columns = useMemo<ColumnDef<DataGridFeatures, HubExtensionView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <div className="flex flex-col">
            <span className="font-medium">{row.original.name}</span>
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
        id: "category",
        header: ({ column }) => (
          <DataGridColumnHeader title="Category" column={column} visibility />
        ),
        cell: ({ row }) => row.original.category,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "tags",
        header: ({ column }) => (
          <DataGridColumnHeader title="Tags" column={column} visibility />
        ),
        cell: ({ row }) => row.original.tags.join(", ") || "none",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  if (!configured) {
    return (
      <EmptyState
        icon={Store}
        title="Browse hub"
        description="Configure a hub URL to browse the extension hub."
      />
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={install.error ?? update.error} />
      <ResourceTable
        title="Browse hub"
        description="Browse and install extensions from the configured hub."
        columns={columns}
        getRowId={(entry) => entry.id}
        getRowLabel={(entry) => `${entry.name ?? entry.id} (hub)`}
        queryKey={["admin", "extension-hub"]}
        query={(request) => {
          const term = request.search?.trim() ?? ""
          const path =
            term === ""
              ? "/api/v1/extensions/hub"
              : "/api/v1/extensions/hub/search"

          return fetchPage<HubExtensionView>(path, {
            page: request.page,
            perPage: request.perPage,
            search: term === "" ? undefined : term,
            filters: hubFilters(request),
          })
        }}
        searchPlaceholder="Search hub…"
        filters={[
          {
            key: "category",
            label: "Category",
            type: "select",
            options: [
              { value: "extension", label: "Extensions" },
              { value: "language", label: "Language packs" },
            ],
          },
          { key: "tag", label: "Tag", type: "text" },
        ]}
        showRowActions={canUpdate}
        rowActions={(entry): RowAction[] =>
          installedIds.has(entry.id)
            ? [
                {
                  label: "Update from hub",
                  icon: RefreshCw,
                  disabled: update.isPending,
                  onSelect: () => update.mutate(entry),
                },
              ]
            : [
                {
                  label: "Install from hub",
                  icon: Download,
                  disabled: install.isPending,
                  onSelect: () => install.mutate(entry),
                },
              ]
        }
      />
    </div>
  )
}
