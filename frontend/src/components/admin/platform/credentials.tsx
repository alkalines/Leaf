import type { ColumnDef } from "@tanstack/react-table"
import { Construction } from "lucide-react"
import { useMemo } from "react"
import type { CredentialView } from "@/client"
import { EmptyState } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import type { Page } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

const emptyCredentialPage = async (): Promise<Page<CredentialView>> => ({
  data: [],
  meta: { page: 1, per_page: 25, total: 0 },
})

/// Administrator API credentials stay inert until the API access system lands
/// in the `add-api-access` change. The card header and a blurred inert table
/// remain visible behind the empty state, and no API request is made.
export function ApiCredentialsSettings() {
  const columns = useMemo<ColumnDef<DataGridFeatures, CredentialView>[]>(
    () =>
      tableColumns<CredentialView>([
        {
          id: "key_id",
          accessorKey: "key_id",
          title: "Key id",
          cell: (row) => <span className="font-medium">{row.key_id}</span>,
          primary: true,
          sorting: true,
          minSize: 220,
        },
        {
          id: "scope",
          title: "Scope",
          cell: (row) => row.scope,
        },
        {
          id: "memo",
          title: "Memo",
          cell: (row) => row.memo,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => (row.revoked ? "revoked" : "active"),
        },
      ]),
    [],
  )

  return (
    <ResourceTable
      title="API credentials"
      description="Credential pairs used to call the panel API."
      placeholder={
        <EmptyState
          icon={Construction}
          title="To be constructed"
          description="API credential management is being built."
        />
      }
      columns={columns}
      getRowId={(credential) => credential.id}
      getRowLabel={(credential) => credential.key_id}
      queryKey={["platform", "credentials"]}
      query={emptyCredentialPage}
    />
  )
}
