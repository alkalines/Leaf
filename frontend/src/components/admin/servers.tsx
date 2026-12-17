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
import { AdminPageHeader, ErrorAlert } from "./common"
import { adminKeys } from "./query-keys"

const serverId = (server: ServerView) => server.id

const columns: ColumnDef<DataGridFeatures, ServerView>[] = [
  {
    accessorKey: "name",
    id: "name",
    header: ({ column }) => (
      <DataGridColumnHeader title="Name" column={column} visibility />
    ),
    cell: ({ row }) => <span className="font-medium">{row.original.name}</span>,
    minSize: 160,
    enableSorting: true,
    enableHiding: false,
    enableResizing: true,
  },
  {
    id: "owner",
    header: ({ column }) => (
      <DataGridColumnHeader title="Owner" column={column} visibility />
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
      <DataGridColumnHeader title="Organization" column={column} visibility />
    ),
    cell: ({ row }) => row.original.organization_id ?? "—",
    enableSorting: false,
    enableHiding: true,
    enableResizing: false,
  },
  {
    id: "node",
    header: ({ column }) => (
      <DataGridColumnHeader title="Node" column={column} visibility />
    ),
    cell: ({ row }) => row.original.node_id,
    enableSorting: false,
    enableHiding: true,
    enableResizing: false,
  },
  {
    id: "state",
    header: ({ column }) => (
      <DataGridColumnHeader title="State" column={column} visibility />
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

export function AdminServersScreen() {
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
        title="Servers"
        description="Every server in the installation, across owners and organizations."
      />
      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border bg-card p-4"
        onSubmit={(event) => {
          event.preventDefault()
          applyFilters()
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-owner-filter">Owner</Label>
          <Input
            id="server-owner-filter"
            placeholder="Owner id"
            value={ownerInput}
            onChange={(event) => setOwnerInput(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-organization-filter">Organization</Label>
          <Input
            id="server-organization-filter"
            placeholder="Organization id"
            value={organizationInput}
            onChange={(event) => setOrganizationInput(event.target.value)}
          />
        </div>
        <Button type="submit">Filter</Button>
        <Button type="button" variant="outline" onClick={clearFilters}>
          Clear
        </Button>
      </form>

      <ErrorAlert error={servers.error} />

      <DataGridCard
        title="Server inventory"
        description="Filter by owner or organization to narrow the list."
        columns={columns}
        data={servers.data ?? []}
        getRowId={serverId}
      />
    </div>
  )
}
