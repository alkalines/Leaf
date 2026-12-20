import type { ColumnDef } from "@tanstack/react-table"
import type { ServerView } from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { StatusBadge, serverStatusTone } from "@/components/ui/badge"
import { tableColumns } from "@/features/admin/columns"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { AdminPageHeader } from "./common"
import { adminKeys } from "./query-keys"

const serverId = (server: ServerView) => server.id

const columns: ColumnDef<DataGridFeatures, ServerView>[] =
  tableColumns<ServerView>([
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
      id: "owner",
      title: "Owner",
      cell: (row) => (
        <div className="flex flex-col">
          <span>{row.owner_id}</span>
          <span className="text-xs text-muted-foreground">
            {row.owner_type}
          </span>
        </div>
      ),
    },
    {
      id: "organization",
      title: "Organization",
      cell: (row) => row.organization_id ?? "—",
    },
    {
      id: "node",
      title: "Node",
      cell: (row) => row.node_id,
    },
    {
      id: "state",
      title: "State",
      cell: (row) => (
        <StatusBadge tone={serverStatusTone(row.status)}>
          {row.status}
        </StatusBadge>
      ),
    },
  ])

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
