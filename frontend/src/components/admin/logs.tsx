import type { ColumnDef } from "@tanstack/react-table"
import { Download, Eye, Trash2, Upload, X } from "lucide-react"
import { useMemo, useState } from "react"
import {
  deletePanelLog,
  downloadPanelLog,
  type PanelLogView,
  tailPanelLog,
  uploadPanelLog,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert, Surface } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Button } from "@/components/ui/button"
import { tableColumns } from "@/features/admin/columns"
import { useAction, useQueryData } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"

import { hasPermission } from "./permissions"

/// The header of a downloaded or uploaded log panel.
function LogPanelHeader({
  title,
  onClose,
}: {
  title: string
  onClose: () => void
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <h2 className="text-sm font-medium">{title}</h2>
      <Button type="button" variant="ghost" size="sm" onClick={onClose}>
        <X className="size-4" />
        Close
      </Button>
    </div>
  )
}

/// Panel log files: listing with level counts, tail, download, delete, and
/// support upload.
export function PanelLogsSection() {
  const account = useSession().data
  const canView = account ? hasPermission(account, "log view") : false
  const canDelete = account ? hasPermission(account, "log delete") : false
  const [selectedName, setSelectedName] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<PanelLogView | null>(null)
  const [downloaded, setDownloaded] = useState<string | null>(null)
  const [uploadedUrl, setUploadedUrl] = useState<string | null>(null)

  const tail = useQueryData(
    ["admin", "logs", selectedName, "tail"],
    async () => {
      if (selectedName === null) {
        return null
      }
      const { data } = await tailPanelLog({
        path: { name: selectedName },
        query: { lines: 200 },
        throwOnError: true,
      })
      return data
    },
    { enabled: selectedName !== null && canView },
  )

  const remove = useAction(
    (name: string) => deletePanelLog({ path: { name }, throwOnError: true }),
    [["admin", "logs"]],
  )
  const download = useAction(async (name: string) => {
    const { data } = await downloadPanelLog({
      path: { name },
      throwOnError: true,
    })
    setDownloaded(data ?? "")
  }, [])
  const upload = useAction(async (name: string) => {
    const { data } = await uploadPanelLog({
      path: { name },
      throwOnError: true,
    })
    setUploadedUrl(data?.url ?? null)
  }, [])

  const columns = useMemo<ColumnDef<DataGridFeatures, PanelLogView>[]>(
    () =>
      tableColumns<PanelLogView>([
        {
          id: "name",
          accessorKey: "name",
          title: "File",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          hideable: false,
        },
        {
          id: "size_bytes",
          accessorKey: "size_bytes",
          title: "Size",
          cell: (row) => row.size_bytes,
        },
        {
          id: "levels",
          title: "Levels",
          cell: (row) =>
            `info ${row.levels.info}, warning ${row.levels.warning}, error ${row.levels.error}`,
        },
      ]),
    [],
  )

  const failure = remove.error ?? download.error ?? upload.error

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Panel logs"
        description="Panel log files, recent lines, downloads, deletion, and support uploads."
        columns={columns}
        getRowId={(row) => row.name}
        getRowLabel={(row) => row.name}
        queryKey={["admin", "logs"]}
        query={(request) =>
          fetchPage<PanelLogView>("/api/v1/panel/logs", request)
        }
        searchPlaceholder="Search log files…"
        filters={[{ key: "name", label: "File", type: "text" }]}
        showRowActions={canView || canDelete}
        rowActions={(row) => {
          const actions: RowAction[] = []
          if (canView) {
            actions.push({
              label: "View tail",
              icon: Eye,
              onSelect: () => setSelectedName(row.name),
            })
            actions.push({
              label: "Download",
              icon: Download,
              disabled: download.isPending,
              onSelect: () => download.mutate(row.name),
            })
            actions.push({
              label: "Upload",
              icon: Upload,
              disabled: upload.isPending,
              onSelect: () => upload.mutate(row.name),
            })
          }
          if (canDelete) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeleting(row),
            })
          }
          return actions
        }}
      />

      {selectedName && canView ? (
        <Surface className="flex flex-col gap-3 p-4">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-sm font-medium">Tail of {selectedName}</h2>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setSelectedName(null)}
            >
              <X className="size-4" />
              Close
            </Button>
          </div>
          <ErrorAlert error={tail.error} />
          <pre className="max-h-96 overflow-auto rounded-lg border bg-muted p-3 text-xs whitespace-pre-wrap">
            {(tail.data?.lines ?? []).join("\n") || "No lines."}
          </pre>
        </Surface>
      ) : null}

      {downloaded !== null ? (
        <Surface className="flex flex-col gap-3 p-4">
          <LogPanelHeader
            title="Downloaded log"
            onClose={() => setDownloaded(null)}
          />
          <pre className="max-h-96 overflow-auto rounded-lg border bg-muted p-3 text-xs whitespace-pre-wrap">
            {downloaded || "Empty file."}
          </pre>
        </Surface>
      ) : null}

      {uploadedUrl ? (
        <Surface className="flex flex-col gap-3 p-4">
          <LogPanelHeader
            title="Uploaded log"
            onClose={() => setUploadedUrl(null)}
          />
          <p className="text-sm break-all">{uploadedUrl}</p>
        </Surface>
      ) : null}

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Delete log file"
        description={
          <>Delete {deleting?.name}? The file cannot be recovered.</>
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => {
          if (deleting) {
            const name = deleting.name
            remove.mutate(name, {
              onSuccess: () => {
                setDeleting(null)
                if (selectedName === name) {
                  setSelectedName(null)
                }
              },
            })
          }
        }}
      />
    </div>
  )
}
