import type { ColumnDef } from "@tanstack/react-table"
import { Construction } from "lucide-react"
import { useMemo } from "react"
import { AdminPageHeader } from "@/components/admin/common"
import { EmptyState } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import type { Page } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

type WebhookRow = {
  id: string
  name: string
  endpoint: string
  events: string
}

/// The admin Webhooks screen stays inert until the unified notification
/// system lands in the `add-server-notifications` change.
const emptyWebhookPage = async (): Promise<Page<WebhookRow>> => ({
  data: [],
  meta: { page: 1, per_page: 25, total: 0 },
})

/// The admin Webhooks placeholder: the card header and a blurred inert table
/// remain visible behind the empty state, and no API request is made.
export function WebhooksScreen() {
  const columns = useMemo<ColumnDef<DataGridFeatures, WebhookRow>[]>(
    () =>
      tableColumns<WebhookRow>([
        {
          id: "name",
          title: "Name",
          cell: (row) => row.name,
          primary: true,
        },
        {
          id: "endpoint",
          title: "Endpoint",
          cell: (row) => row.endpoint,
        },
        {
          id: "events",
          title: "Events",
          cell: (row) => row.events,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Webhooks"
        description="Global event deliveries to external endpoints."
      />
      <ResourceTable
        title="Global webhooks"
        description="Deliver global events to external endpoints."
        placeholder={
          <EmptyState
            icon={Construction}
            title="To be constructed"
            description="Global webhook management is being built."
          />
        }
        columns={columns}
        getRowId={(row) => row.id}
        queryKey={["admin", "webhooks"]}
        query={emptyWebhookPage}
      />
    </div>
  )
}
