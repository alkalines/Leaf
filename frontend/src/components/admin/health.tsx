import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { RefreshCw } from "lucide-react"
import { useMemo } from "react"
import {
  getPanelHealth,
  type HealthReportView,
  refreshPanelHealth,
} from "@/client"
import { StatCard } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge, type BadgeVariant } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { filterItems } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"

type HealthCheck = HealthReportView["checks"][number]

function healthTone(status: string): BadgeVariant {
  switch (status) {
    case "ok":
      return "outline"
    case "warning":
      return "secondary"
    case "failed":
      return "destructive"
    default:
      return "secondary"
  }
}

/// The panel health checks and a refresh action.
export function HealthScreen() {
  const queryClient = useQueryClient()
  const health = useQuery({
    queryKey: ["admin", "health"],
    queryFn: async () => {
      try {
        const { data } = await getPanelHealth({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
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
    () => [
      {
        accessorKey: "title",
        id: "title",
        header: ({ column }) => (
          <DataGridColumnHeader title="Check" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.title}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "status",
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={healthTone(row.original.status)}>
            {row.original.status}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "message",
        id: "message",
        header: ({ column }) => (
          <DataGridColumnHeader title="Message" column={column} visibility />
        ),
        cell: ({ row }) => row.original.message,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
              <Badge variant={healthTone(report.status)}>{report.status}</Badge>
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
        query={async (request) => {
          const checks = report?.checks ?? []
          const term = request.search?.trim().toLowerCase() ?? ""
          const searched =
            term === ""
              ? checks
              : checks.filter((check) =>
                  [check.title, check.status, check.message].some((value) =>
                    value.toLowerCase().includes(term),
                  ),
                )
          const filtered = filterItems(searched, request.filter)
          const start = (request.page - 1) * request.perPage

          return {
            data: filtered.slice(start, start + request.perPage),
            meta: {
              page: request.page,
              per_page: request.perPage,
              total: filtered.length,
            },
          }
        }}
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
