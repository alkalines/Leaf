import { useQuery } from "@tanstack/react-query"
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
import { Surface } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { useAction } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"

/// Panel log files: listing with level counts, tail, download, delete, and
/// support upload.
export function LogsScreen() {
  const account = useSession().data
  const canView = account ? hasPermission(account, "log view") : false
  const canDelete = account ? hasPermission(account, "log delete") : false
  const [selectedName, setSelectedName] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<PanelLogView | null>(null)
  const [downloaded, setDownloaded] = useState<string | null>(null)
  const [uploadedUrl, setUploadedUrl] = useState<string | null>(null)

  const tail = useQuery({
    queryKey: ["admin", "logs", selectedName, "tail"],
    enabled: selectedName !== null && canView,
    queryFn: async () => {
      if (selectedName === null) {
        return null
      }
      try {
        const { data } = await tailPanelLog({
          path: { name: selectedName },
          query: { lines: 200 },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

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
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="File" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        accessorKey: "size_bytes",
        id: "size_bytes",
        header: ({ column }) => (
          <DataGridColumnHeader title="Size" column={column} visibility />
        ),
        cell: ({ row }) => row.original.size_bytes,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "levels",
        header: ({ column }) => (
          <DataGridColumnHeader title="Levels" column={column} visibility />
        ),
        cell: ({ row }) =>
          `info ${row.original.levels.info}, warning ${row.original.levels.warning}, error ${row.original.levels.error}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const failure = remove.error ?? download.error ?? upload.error

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Logs"
        description="Panel log files, recent lines, downloads, deletion, and support uploads."
      />

      <ErrorAlert error={failure} />

      <ResourceTable
        title="Log files"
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
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-sm font-medium">Downloaded log</h2>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setDownloaded(null)}
            >
              <X className="size-4" />
              Close
            </Button>
          </div>
          <pre className="max-h-96 overflow-auto rounded-lg border bg-muted p-3 text-xs whitespace-pre-wrap">
            {downloaded || "Empty file."}
          </pre>
        </Surface>
      ) : null}

      {uploadedUrl ? (
        <Surface className="flex flex-col gap-3 p-4">
          <div className="flex items-center justify-between gap-3">
            <h2 className="text-sm font-medium">Uploaded log</h2>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setUploadedUrl(null)}
            >
              <X className="size-4" />
              Close
            </Button>
          </div>
          <p className="text-sm break-all">{uploadedUrl}</p>
        </Surface>
      ) : null}

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete log file</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? The file cannot be recovered.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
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
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
