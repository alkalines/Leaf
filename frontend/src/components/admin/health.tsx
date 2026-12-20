// server-paging: allowed — panel health checks arrive in one report
import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { RefreshCw } from "lucide-react"
import { useMemo } from "react"
import {
  getPanelHealth,
  type HealthReportView,
  refreshPanelHealth,
} from "@/client"
import { ErrorAlert, StatCard } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { healthTone, StatusBadge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { tableColumns } from "@/features/admin/columns"
import { useQueryData } from "@/features/admin/kit"
import { clientPage } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"

import { AdminPageHeader } from "./common"

type HealthCheck = HealthReportView["checks"][number]

/// The panel health checks and a refresh action.
export function HealthScreen() {
  const queryClient = useQueryClient()
  const health = useQueryData(["admin", "health"], async () => {
    const { data } = await getPanelHealth({ throwOnError: true })
    return data
  })
  const refresh = useMutation({
    mutationFn: async () => {
      const { data } = await refreshPanelHealth({ throwOnError: true })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["admin", "health"], data)
    },
  })

  const report = health.data
  const failed = report
    ? report.checks.filter((check) => check.status === "failed").length
    : 0
  const warnings = report
    ? report.checks.filter((check) => check.status === "warning").length
    : 0

  const columns = useMemo<ColumnDef<DataGridFeatures, HealthCheck>[]>(
    () =>
      tableColumns<HealthCheck>([
        {
          id: "title",
          accessorKey: "title",
          title: "Check",
          cell: (row) => <span className="font-medium">{row.title}</span>,
          hideable: false,
        },
        {
          id: "status",
          accessorKey: "status",
          title: "Status",
          cell: (row) => (
            <StatusBadge tone={healthTone(row.status)}>
              {row.status}
            </StatusBadge>
          ),
        },
        {
          id: "message",
          accessorKey: "message",
          title: "Message",
          cell: (row) => row.message,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Health"
        description="Panel and node health checks."
        actions={
          <Button
            variant="outline"
            disabled={refresh.isPending}
            onClick={() => refresh.mutate(undefined)}
          >
            <RefreshCw className="size-4" />
            {refresh.isPending ? "Refreshing..." : "Refresh checks"}
          </Button>
        }
      />

      <ErrorAlert error={health.error ?? refresh.error} />

      <div className="grid gap-3 sm:grid-cols-3">
        <StatCard
          label="Overall status"
          value={
            report ? (
              <StatusBadge tone={healthTone(report.status)}>
                {report.status}
              </StatusBadge>
            ) : (
              "Loading"
            )
          }
          hint={report ? `Checked at ${report.checked_at}` : "Loading checks."}
        />
        <StatCard label="Failed checks" value={failed} />
        <StatCard label="Warnings" value={warnings} />
      </div>

      <ResourceTable
        title="Checks"
        columns={columns}
        getRowId={(check) => check.id}
        getRowLabel={(check) => check.title}
        queryKey={["admin", "health", "checks", report]}
        query={async (request) =>
          clientPage(report?.checks ?? [], request, (check) =>
            [check.title, check.status, check.message].join(" "),
          )
        }
        searchPlaceholder="Search checks…"
        filters={[
          { key: "title", label: "Check", type: "text" },
          {
            key: "status",
            label: "Status",
            type: "select",
            options: [
              { value: "ok", label: "ok" },
              { value: "warning", label: "warning" },
              { value: "failed", label: "failed" },
            ],
          },
          { key: "message", label: "Message", type: "text" },
        ]}
        showRowActions={false}
      />
    </div>
  )
}
