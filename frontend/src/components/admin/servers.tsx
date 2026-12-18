import { useQuery } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import { adminListServers, type ServerView } from "@/client"
import { DataGridCard } from "@/components/data-grid"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { toApiError } from "@/lib/api"
import { type LanguageContextValue, useTranslation } from "@/lib/i18n"
import { AdminPageHeader, ErrorAlert } from "./common"
import { adminKeys } from "./query-keys"

const serverId = (server: ServerView) => server.id

function buildColumns(
  t: LanguageContextValue["t"],
): ColumnDef<DataGridFeatures, ServerView>[] {
  return [
    {
      accessorKey: "name",
      id: "name",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.name")}
          column={column}
          visibility
        />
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
      id: "owner",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.owner")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => (
        <div className="flex flex-col">
          <span>{row.original.owner_id}</span>
          <span className="text-xs text-muted-foreground">
            {row.original.owner_type}
          </span>
        </div>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "organization",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.organization")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => row.original.organization_id ?? "—",
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "node",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.node")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => row.original.node_id,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "state",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.state")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => (
        <Badge variant={serverStatusTone(row.original.status)}>
          {row.original.status}
        </Badge>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
  ]
}

export function AdminServersScreen() {
  const { t } = useTranslation()
  const columns = buildColumns(t)
  const [ownerInput, setOwnerInput] = useState("")
  const [organizationInput, setOrganizationInput] = useState("")
  const [filters, setFilters] = useState({ ownerId: "", organizationId: "" })

  const servers = useQuery({
    queryKey: adminKeys.servers(filters.ownerId, filters.organizationId),
    queryFn: async () => {
      try {
        const { data } = await adminListServers({
          query: {
            owner_id: filters.ownerId === "" ? undefined : filters.ownerId,
            organization_id:
              filters.organizationId === ""
                ? undefined
                : filters.organizationId,
          },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const applyFilters = () => {
    setFilters({
      ownerId: ownerInput.trim(),
      organizationId: organizationInput.trim(),
    })
  }

  const clearFilters = () => {
    setOwnerInput("")
    setOrganizationInput("")
    setFilters({ ownerId: "", organizationId: "" })
  }

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title={t("admin.servers.title")}
        description={t("admin.servers.description")}
      />
      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border bg-card p-4"
        onSubmit={(event) => {
          event.preventDefault()
          applyFilters()
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-owner-filter">{t("common.owner")}</Label>
          <Input
            id="server-owner-filter"
            placeholder={t("admin.servers.ownerId")}
            value={ownerInput}
            onChange={(event) => setOwnerInput(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-organization-filter">
            {t("common.organization")}
          </Label>
          <Input
            id="server-organization-filter"
            placeholder={t("admin.servers.organizationId")}
            value={organizationInput}
            onChange={(event) => setOrganizationInput(event.target.value)}
          />
        </div>
        <Button type="submit">{t("common.filter")}</Button>
        <Button type="button" variant="outline" onClick={clearFilters}>
          {t("common.clear")}
        </Button>
      </form>

      <ErrorAlert error={servers.error} />

      <DataGridCard
        title={t("admin.servers.inventory")}
        description={t("admin.servers.inventoryDesc")}
        columns={columns}
        data={servers.data ?? []}
        getRowId={serverId}
      />
    </div>
  )
}
