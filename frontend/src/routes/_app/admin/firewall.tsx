import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { Construction } from "lucide-react"
import { useMemo } from "react"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { EmptyState } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import type { Page } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

export const Route = createFileRoute("/_app/admin/firewall")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["firewall list"])
  },
  component: FirewallScreen,
})

type FirewallRow = {
  id: string
  node: string
  status: string
  rules: string
}

/// The Firewalls screen stays inert until node host firewall (UFW) management
/// lands in the `add-node-firewall` change.
const emptyFirewallPage = async (): Promise<Page<FirewallRow>> => ({
  data: [],
  meta: { page: 1, per_page: 25, total: 0 },
})

/// The admin Firewalls placeholder: the card header and a blurred inert table
/// remain visible behind the empty state, and no API request is made.
function FirewallScreen() {
  const columns = useMemo<ColumnDef<DataGridFeatures, FirewallRow>[]>(
    () => [
      {
        accessorKey: "node",
        id: "node",
        header: ({ column }) => (
          <DataGridColumnHeader title="Node" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.node}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => row.original.status,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "rules",
        header: ({ column }) => (
          <DataGridColumnHeader title="Rules" column={column} visibility />
        ),
        cell: ({ row }) => row.original.rules,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Firewalls"
        description="Host firewall rules applied to each node."
      />
      <ResourceTable
        title="Node firewalls"
        description="Control each node's host firewall."
        placeholder={
          <EmptyState
            icon={Construction}
            title="To be constructed"
            description="Node firewall management is being built."
          />
        }
        columns={columns}
        getRowId={(row) => row.id}
        queryKey={["firewall", "nodes"]}
        query={emptyFirewallPage}
      />
    </div>
  )
}
