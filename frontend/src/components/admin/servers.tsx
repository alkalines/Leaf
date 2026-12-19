import type { ColumnDef } from "@tanstack/react-table"
import type { ServerView } from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { AdminPageHeader } from "./common"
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
  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="VMs"
        description="Virtual machines across owners and organizations."
      />

      <ResourceTable
        title="VM inventory"
        description="Filter by owner or organization to narrow the list."
        columns={columns}
        getRowId={serverId}
        queryKey={adminKeys.servers}
        query={(request) =>
          fetchPage<ServerView>("/api/v1/admin/servers", request)
        }
        searchPlaceholder="Search VMs…"
        filters={[
          {
            key: "owner_id",
            label: "Owner",
            type: "text",
            operators: ["eq"],
          },
          {
            key: "organization_id",
            label: "Organization",
            type: "text",
            operators: ["eq"],
          },
          { key: "state", label: "State", type: "text", operators: ["eq"] },
          { key: "kind", label: "Kind", type: "text", operators: ["eq"] },
        ]}
        showRowActions={false}
      />
    </div>
  )
}
