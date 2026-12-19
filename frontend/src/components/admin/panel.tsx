import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import {
  applyPanelUpdate,
  checkPanelUpdate,
  getPanelOperations,
  getPanelUpdateStatus,
  type SearchHitView,
  searchPanel,
  setMaintenance,
  setUpdateRunning,
} from "@/client"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Section, useAction, useList } from "@/features/admin/kit"
import { filterItems } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { isRootAdmin } from "./permissions"

/// Panel operations and the resource search table, stacked without page-level
/// tabs.
export function AdminPanelSections() {
  const session = useSession()
  const root = session.data ? isRootAdmin(session.data) : false
  const operations = useList(["panel", "operations"], async () => {
    const { data } = await getPanelOperations({ throwOnError: true })

    return data ? [data] : []
  })
  const updateStatus = useList(
    ["panel", "update-status"],
    async () => {
      const { data } = await getPanelUpdateStatus({ throwOnError: true })

      return data ? [data] : []
    },
    root,
  )

  const invalidate = [
    ["panel", "operations"],
    ["panel", "update-status"],
  ]

  const current = operations.data?.[0]
  const updateStatusRecord = updateStatus.data?.[0]
  const updateEntryEnabled =
    updateStatusRecord?.dashboard_entry_enabled ??
    current?.update_entry_enabled ??
    true
  const toggleMaintenance = useAction(async () => {
    await setMaintenance({
      body: { enabled: !(current?.maintenance ?? false) },
      throwOnError: true,
    })
  }, invalidate)
  const toggleUpdate = useAction(async () => {
    await setUpdateRunning({
      body: { running: !(current?.update_running ?? false) },
      throwOnError: true,
    })
  }, invalidate)

  const [updateAvailable, setUpdateAvailable] = useState<string | null>(null)
  const checkUpdate = useAction(async () => {
    const { data } = await checkPanelUpdate({ throwOnError: true })
    setUpdateAvailable(
      data?.available ? (data.version ?? "available") : "up to date",
    )
  }, invalidate)
  const applyUpdate = useAction(async () => {
    await applyPanelUpdate({ body: {}, throwOnError: true })
  }, invalidate)

  const searchColumns = useMemo<ColumnDef<DataGridFeatures, SearchHitView>[]>(
    () => [
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "label",
        id: "label",
        header: ({ column }) => (
          <DataGridColumnHeader title="Label" column={column} visibility />
        ),
        cell: ({ row }) => row.original.label,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <Section
        title="Operations"
        error={
          toggleMaintenance.error ??
          toggleUpdate.error ??
          checkUpdate.error ??
          applyUpdate.error ??
          updateStatus.error
        }
      >
        {current ? (
          <p className="text-sm text-muted-foreground">
            Maintenance:{" "}
            <Badge variant={current.maintenance ? "secondary" : "outline"}>
              {current.maintenance ? "on" : "off"}
            </Badge>
            {updateEntryEnabled ? (
              <>
                {" "}
                Update running:{" "}
                <Badge
                  variant={current.update_running ? "secondary" : "outline"}
                >
                  {current.update_running ? "yes" : "no"}
                </Badge>
              </>
            ) : null}
          </p>
        ) : null}
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={toggleMaintenance.isPending}
            onClick={() => toggleMaintenance.mutate(undefined)}
          >
            {current?.maintenance
              ? "Disable maintenance"
              : "Enable maintenance"}
          </Button>
          {updateEntryEnabled ? (
            <>
              <Button
                variant="outline"
                size="sm"
                disabled={toggleUpdate.isPending}
                onClick={() => toggleUpdate.mutate(undefined)}
              >
                {current?.update_running ? "Finish update" : "Start update"}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={checkUpdate.isPending}
                onClick={() => checkUpdate.mutate(undefined)}
              >
                Check update
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={applyUpdate.isPending}
                onClick={() => applyUpdate.mutate(undefined)}
              >
                Apply update
              </Button>
            </>
          ) : null}
        </div>
        {updateEntryEnabled && updateAvailable ? (
          <p className="text-sm text-muted-foreground">{updateAvailable}</p>
        ) : null}
        {updateEntryEnabled && updateStatusRecord ? (
          <div className="flex flex-col gap-2 text-sm">
            <p className="text-muted-foreground">
              Update {updateStatusRecord.state ?? "idle"}:{" "}
              {updateStatusRecord.current_version}
              {updateStatusRecord.target_version
                ? ` -> ${updateStatusRecord.target_version}`
                : ""}
            </p>
            {updateStatusRecord.steps.length > 0 ? (
              <ul className="flex flex-col gap-1">
                {updateStatusRecord.steps.map((step) => (
                  <li key={step.step} className="flex items-center gap-2">
                    <Badge
                      variant={
                        step.state === "failed"
                          ? "destructive"
                          : step.state === "running"
                            ? "secondary"
                            : "outline"
                      }
                    >
                      {step.state}
                    </Badge>
                    <span>{step.step}</span>
                    {step.reason ? (
                      <span className="text-muted-foreground">
                        {step.reason}
                      </span>
                    ) : null}
                  </li>
                ))}
              </ul>
            ) : null}
            {updateStatusRecord.failed_step ? (
              <p className="text-destructive">
                Failed at {updateStatusRecord.failed_step}
                {updateStatusRecord.reason
                  ? `: ${updateStatusRecord.reason}`
                  : ""}
              </p>
            ) : null}
          </div>
        ) : null}
      </Section>

      <ResourceTable
        title="Search"
        description="Find panel resources by name."
        columns={searchColumns}
        getRowId={(hit) => `${hit.kind}-${hit.id}`}
        queryKey={["panel", "search"]}
        query={async (request) => {
          const term = (request.search ?? "").trim()
          if (term === "") {
            return {
              data: [],
              meta: { page: 1, per_page: request.perPage, total: 0 },
            }
          }
          const { data } = await searchPanel({
            query: { q: term },
            throwOnError: true,
          })
          const hits = filterItems(data?.data ?? [], request.filter)
          const start = (request.page - 1) * request.perPage
          return {
            data: hits.slice(start, start + request.perPage),
            meta: {
              page: request.page,
              per_page: request.perPage,
              total: hits.length,
            },
          }
        }}
        searchPlaceholder="Search panel resources…"
        showRowActions={false}
      />
    </div>
  )
}
