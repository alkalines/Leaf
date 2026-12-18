import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import {
  deletePanelLog,
  deletePanelLogs,
  downloadPanelLog,
  listPanelLogs,
  tailPanelLog,
  uploadPanelLog,
} from "@/client"
import { Button } from "@/components/ui/button"
import { DataTable, Section } from "@/features/admin/kit"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

/// Panel log files: listing with level counts, tail, download, delete, and
/// support upload.
export function LogsScreen() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canView = account ? hasPermission(account, "log view") : false
  const canDelete = account ? hasPermission(account, "log delete") : false
  const [selectedName, setSelectedName] = useState<string | null>(null)
  const [selectedNames, setSelectedNames] = useState<string[]>([])
  const [downloaded, setDownloaded] = useState<string | null>(null)
  const [uploadedUrl, setUploadedUrl] = useState<string | null>(null)

  const logs = useQuery({
    queryKey: ["admin", "logs"],
    queryFn: async () => {
      try {
        const { data } = await listPanelLogs({ throwOnError: true })

        return data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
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

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["admin", "logs"] })
  }
  const remove = useMutation({
    mutationFn: async (name: string) => {
      await deletePanelLog({ path: { name }, throwOnError: true })
    },
    onSuccess: invalidate,
  })
  const removeSelected = useMutation({
    mutationFn: async () => {
      await deletePanelLogs({
        body: { files: selectedNames },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setSelectedNames([])
      invalidate()
    },
  })
  const download = useMutation({
    mutationFn: async (name: string) => {
      const { data } = await downloadPanelLog({
        path: { name },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => setDownloaded(data ?? ""),
  })
  const upload = useMutation({
    mutationFn: async (name: string) => {
      const { data } = await uploadPanelLog({
        path: { name },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => setUploadedUrl(data?.url ?? null),
  })

  const failure =
    logs.error ??
    tail.error ??
    remove.error ??
    removeSelected.error ??
    download.error ??
    upload.error

  function toggle(name: string) {
    setSelectedNames((previous) =>
      previous.includes(name)
        ? previous.filter((item) => item !== name)
        : [...previous, name],
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Logs"
        description="Panel log files, recent lines, downloads, deletion, and support uploads."
        actions={
          canDelete && selectedNames.length > 0 ? (
            <Button
              variant="destructive"
              disabled={removeSelected.isPending}
              onClick={() => removeSelected.mutate(undefined)}
            >
              Delete selected ({selectedNames.length})
            </Button>
          ) : null
        }
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Section title="Log files" error={logs.error}>
        <DataTable
          rows={logs.data ?? []}
          rowKey={(row) => row.name}
          columns={[
            {
              header: "",
              render: (row) =>
                canDelete ? (
                  <input
                    type="checkbox"
                    aria-label={`Select ${row.name}`}
                    checked={selectedNames.includes(row.name)}
                    onChange={() => toggle(row.name)}
                  />
                ) : null,
            },
            { header: "File", render: (row) => row.name },
            { header: "Size", render: (row) => row.size_bytes },
            {
              header: "Levels",
              render: (row) =>
                `info ${row.levels.info}, warning ${row.levels.warning}, error ${row.levels.error}`,
            },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  {canView ? (
                    <>
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => setSelectedName(row.name)}
                      >
                        View tail
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={download.isPending}
                        onClick={() => download.mutate(row.name)}
                      >
                        Download
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={upload.isPending}
                        onClick={() => upload.mutate(row.name)}
                      >
                        Upload
                      </Button>
                    </>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.name)}
                    >
                      Delete
                    </Button>
                  ) : null}
                </span>
              ),
            },
          ]}
        />
      </Section>

      {selectedName && canView ? (
        <Section title={`Tail of ${selectedName}`} error={tail.error}>
          <pre className="max-h-96 overflow-auto rounded-md bg-muted p-3 text-xs whitespace-pre-wrap">
            {(tail.data?.lines ?? []).join("\n") || "No lines."}
          </pre>
        </Section>
      ) : null}

      {downloaded !== null ? (
        <Section title="Downloaded log">
          <pre className="max-h-96 overflow-auto rounded-md bg-muted p-3 text-xs whitespace-pre-wrap">
            {downloaded || "Empty file."}
          </pre>
        </Section>
      ) : null}

      {uploadedUrl ? (
        <Section title="Uploaded log">
          <p className="text-sm">{uploadedUrl}</p>
        </Section>
      ) : null}
    </div>
  )
}
