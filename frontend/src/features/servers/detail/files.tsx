import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import {
  Copy,
  Download,
  FileArchive,
  FolderPlus,
  Link2,
  Lock,
  Pencil,
  Search,
  Settings2,
  Trash2,
  Upload,
  X,
} from "lucide-react"
import { useMemo, useState } from "react"
import {
  chmodServerFile,
  compressServerFiles,
  copyServerFile,
  createServerDirectory,
  createSignedFileUrl,
  type DownloadedFileView,
  decompressServerFile,
  deleteServerFile,
  downloadServerFile,
  type FileEntryView,
  pullServerFile,
  renameServerFile,
  searchServerFiles,
  uploadServerFile,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import {
  EmptyState,
  PageHeader,
  SettingsGroup,
  SettingsRow,
  Surface,
} from "@/components/interface/primitives"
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
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import {
  fetchPage,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import {
  ResourceTable,
  type ResourceTableAction,
  type RowAction,
} from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"

function splitList(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

function localPage<T extends object>(
  items: T[],
  request: PageRequest,
  label: (item: T) => string,
): Page<T> {
  const filtered = filterItems(items, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((item) => label(item).toLowerCase().includes(term))
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

type ToolKind =
  | "search"
  | "directory"
  | "copy"
  | "compress"
  | "decompress"
  | "pull"
  | "signed"

const TOOL_COPY: Record<
  ToolKind,
  { title: string; description: string; submit: string }
> = {
  search: {
    title: "Search files",
    description: "Find entries under a root by pattern.",
    submit: "Search files",
  },
  directory: {
    title: "Create directory",
    description: "Create one directory inside the server root.",
    submit: "Create directory",
  },
  copy: {
    title: "Copy file",
    description: "Copy one path to another inside the server root.",
    submit: "Copy",
  },
  compress: {
    title: "Compress files",
    description: "Archive one or more paths into a new archive.",
    submit: "Compress",
  },
  decompress: {
    title: "Decompress archive",
    description: "Extract an archive into a destination directory.",
    submit: "Decompress",
  },
  pull: {
    title: "Pull URL",
    description: "Download a remote URL into the server.",
    submit: "Pull URL",
  },
  signed: {
    title: "Create signed URL",
    description: "Mint a temporary URL to download or upload one path.",
    submit: "Create signed URL",
  },
}

/// File search, directory creation, copy, archive, remote pull, and signed
/// transfer URLs for one server.
export function ServerFileTools({
  server,
  onChanged,
}: {
  server: { id: string }
  onChanged?: () => void
}) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const [tool, setTool] = useState<ToolKind | null>(null)
  const [searchPath, setSearchPath] = useState("")
  const [searchPattern, setSearchPattern] = useState("")
  const [results, setResults] = useState<FileEntryView[]>([])
  const [directoryPath, setDirectoryPath] = useState("")
  const [copyFrom, setCopyFrom] = useState("")
  const [copyTo, setCopyTo] = useState("")
  const [compressSources, setCompressSources] = useState("")
  const [compressDestination, setCompressDestination] = useState("")
  const [compressFormat, setCompressFormat] = useState("tar.gz")
  const [decompressSource, setDecompressSource] = useState("")
  const [decompressDestination, setDecompressDestination] = useState("")
  const [pullUrl, setPullUrl] = useState("")
  const [pullDirectory, setPullDirectory] = useState("")
  const [pullFilename, setPullFilename] = useState("")
  const [pullHeader, setPullHeader] = useState("")
  const [signedPath, setSignedPath] = useState("")
  const [signedAction, setSignedAction] = useState("download")
  const [signedUrl, setSignedUrl] = useState("")

  const afterChange = () => {
    setTool(null)
    onChanged?.()
    void queryClient.invalidateQueries({
      queryKey: ["server", server.id, "files"],
    })
  }

  const search = useMutation({
    mutationFn: async () => {
      const { data } = await searchServerFiles({
        path: { id: server.id },
        query: {
          path: searchPath.trim() === "" ? undefined : searchPath.trim(),
          pattern: searchPattern,
        },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    onSuccess: (items) => {
      setResults(items)
      setTool(null)
    },
  })

  const makeDirectory = useMutation({
    mutationFn: async () => {
      await createServerDirectory({
        path: { id: server.id },
        body: { path: directoryPath },
        throwOnError: true,
      })
    },
    onSuccess: afterChange,
  })

  const copy = useMutation({
    mutationFn: async () => {
      await copyServerFile({
        path: { id: server.id },
        body: { path: copyFrom, new_path: copyTo },
        throwOnError: true,
      })
    },
    onSuccess: afterChange,
  })

  const compress = useMutation({
    mutationFn: async () => {
      await compressServerFiles({
        path: { id: server.id },
        body: {
          sources: splitList(compressSources),
          destination: compressDestination,
          format: compressFormat,
        },
        throwOnError: true,
      })
    },
    onSuccess: afterChange,
  })

  const decompress = useMutation({
    mutationFn: async () => {
      await decompressServerFile({
        path: { id: server.id },
        body: {
          source: decompressSource,
          destination: decompressDestination,
        },
        throwOnError: true,
      })
    },
    onSuccess: afterChange,
  })

  const pull = useMutation({
    mutationFn: async () => {
      await pullServerFile({
        path: { id: server.id },
        body: {
          url: pullUrl,
          directory: pullDirectory,
          filename: pullFilename,
          header: pullHeader.trim() === "" ? undefined : pullHeader,
        },
        throwOnError: true,
      })
    },
    onSuccess: afterChange,
  })

  const signed = useMutation({
    mutationFn: async () => {
      const { data } = await createSignedFileUrl({
        path: { id: server.id },
        body: { action: signedAction, path: signedPath },
        throwOnError: true,
      })

      return data?.url ?? ""
    },
    onSuccess: (url) => {
      setSignedUrl(url)
      setTool(null)
    },
  })

  const failure =
    search.error ??
    makeDirectory.error ??
    copy.error ??
    compress.error ??
    decompress.error ??
    pull.error ??
    signed.error

  const pending =
    search.isPending ||
    makeDirectory.isPending ||
    copy.isPending ||
    compress.isPending ||
    decompress.isPending ||
    pull.isPending ||
    signed.isPending

  const submitTool = () => {
    switch (tool) {
      case "search":
        search.mutate()
        break
      case "directory":
        makeDirectory.mutate()
        break
      case "copy":
        copy.mutate()
        break
      case "compress":
        compress.mutate()
        break
      case "decompress":
        decompress.mutate()
        break
      case "pull":
        pull.mutate()
        break
      case "signed":
        signed.mutate()
        break
    }
  }

  const resultColumns = useMemo<ColumnDef<DataGridFeatures, FileEntryView>[]>(
    () => [
      {
        id: "path",
        header: ({ column }) => (
          <DataGridColumnHeader title="Path" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.path}</span>
        ),
        minSize: 160,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "size_bytes",
        header: ({ column }) => (
          <DataGridColumnHeader title="Size" column={column} visibility />
        ),
        cell: ({ row }) => row.original.size_bytes,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const copyText = tool ? TOOL_COPY[tool] : TOOL_COPY.search

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />
      <SettingsGroup
        title="File tools"
        description="Search, directories, copy, archives, remote pull, and signed URLs."
      >
        <SettingsRow
          title="Search files"
          description="Find entries under a root by pattern."
        >
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setTool("search")}
          >
            <Search className="size-3.5" />
            Search files
          </Button>
        </SettingsRow>
        {access.can("file.create") ? (
          <>
            <SettingsRow
              title="Create directory"
              description="Create one directory inside the server root."
            >
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setTool("directory")}
              >
                <FolderPlus className="size-3.5" />
                Create directory
              </Button>
            </SettingsRow>
            <SettingsRow
              title="Copy file"
              description="Copy one path to another inside the server root."
            >
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setTool("copy")}
              >
                <Copy className="size-3.5" />
                Copy
              </Button>
            </SettingsRow>
            <SettingsRow
              title="Pull URL"
              description="Download a remote URL into the server."
            >
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setTool("pull")}
              >
                <Download className="size-3.5" />
                Pull URL
              </Button>
            </SettingsRow>
          </>
        ) : null}
        {access.can("file.archive") ? (
          <>
            <SettingsRow
              title="Compress files"
              description="Archive one or more paths into a new archive."
            >
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setTool("compress")}
              >
                <FileArchive className="size-3.5" />
                Compress
              </Button>
            </SettingsRow>
            <SettingsRow
              title="Decompress archive"
              description="Extract an archive into a destination directory."
            >
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setTool("decompress")}
              >
                <FileArchive className="size-3.5" />
                Decompress
              </Button>
            </SettingsRow>
          </>
        ) : null}
        <SettingsRow
          title="Signed URL"
          description="Mint a download or upload URL for one path."
        >
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setTool("signed")}
          >
            <Link2 className="size-3.5" />
            Create signed URL
          </Button>
        </SettingsRow>
        <SettingsRow
          title="Clear results"
          description="Hide search results and the signed URL."
        >
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              setResults([])
              setSignedUrl("")
            }}
          >
            <X className="size-3.5" />
            Clear results
          </Button>
        </SettingsRow>
      </SettingsGroup>

      {signedUrl ? (
        <Surface className="p-3">
          <p role="status" className="text-xs break-all text-muted-foreground">
            {signedUrl}
          </p>
        </Surface>
      ) : null}

      {results.length > 0 ? (
        <ResourceTable
          title="Search results"
          description="Files matching the search pattern."
          columns={resultColumns}
          getRowId={(entry) => entry.path}
          getRowLabel={(entry) => entry.path}
          queryKey={[
            "server",
            server.id,
            "files",
            "search-results",
            results.map((entry) => entry.path).join(","),
          ]}
          query={async (request) =>
            localPage(
              results,
              request,
              (entry) => `${entry.path} ${entry.kind}`,
            )
          }
          filters={[
            { key: "path", label: "Path", type: "text" },
            { key: "kind", label: "Kind", type: "text" },
            { key: "size_bytes", label: "Size", type: "number" },
          ]}
          showRowActions={false}
        />
      ) : null}

      <FormSheet
        open={tool !== null}
        onOpenChange={(open) => {
          if (!open) {
            setTool(null)
          }
        }}
        title={copyText.title}
        description={copyText.description}
        submitLabel={copyText.submit}
        pending={pending}
        error={failure}
        onSubmit={submitTool}
      >
        {tool === "search" ? (
          <>
            <Field
              id="file-search-path"
              label="Search root"
              value={searchPath}
              onChange={setSearchPath}
            />
            <Field
              id="file-search-pattern"
              label="Pattern"
              value={searchPattern}
              onChange={setSearchPattern}
              required
            />
          </>
        ) : null}
        {tool === "directory" ? (
          <Field
            id="file-directory-path"
            label="Directory path"
            value={directoryPath}
            onChange={setDirectoryPath}
            required
          />
        ) : null}
        {tool === "copy" ? (
          <>
            <Field
              id="file-copy-from"
              label="From"
              value={copyFrom}
              onChange={setCopyFrom}
              required
            />
            <Field
              id="file-copy-to"
              label="To"
              value={copyTo}
              onChange={setCopyTo}
              required
            />
          </>
        ) : null}
        {tool === "compress" ? (
          <>
            <Field
              id="file-compress-sources"
              label="Sources (comma-separated)"
              value={compressSources}
              onChange={setCompressSources}
              required
            />
            <Field
              id="file-compress-destination"
              label="Archive path"
              value={compressDestination}
              onChange={setCompressDestination}
              required
            />
            <Field
              id="file-compress-format"
              label="Format"
              value={compressFormat}
              onChange={setCompressFormat}
              required
            />
          </>
        ) : null}
        {tool === "decompress" ? (
          <>
            <Field
              id="file-decompress-source"
              label="Archive path"
              value={decompressSource}
              onChange={setDecompressSource}
              required
            />
            <Field
              id="file-decompress-destination"
              label="Destination directory"
              value={decompressDestination}
              onChange={setDecompressDestination}
              required
            />
          </>
        ) : null}
        {tool === "pull" ? (
          <>
            <Field
              id="file-pull-url"
              label="URL"
              value={pullUrl}
              onChange={setPullUrl}
              required
            />
            <Field
              id="file-pull-directory"
              label="Directory"
              value={pullDirectory}
              onChange={setPullDirectory}
              required
            />
            <Field
              id="file-pull-filename"
              label="Filename"
              value={pullFilename}
              onChange={setPullFilename}
              required
            />
            <Field
              id="file-pull-header"
              label="Header (optional)"
              value={pullHeader}
              onChange={setPullHeader}
            />
          </>
        ) : null}
        {tool === "signed" ? (
          <>
            <Field
              id="file-signed-path"
              label="Path"
              value={signedPath}
              onChange={setSignedPath}
              required
            />
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="file-signed-action">Action</Label>
              <SelectInput
                id="file-signed-action"
                value={signedAction}
                onChange={setSignedAction}
              >
                <SelectOption value="download">Download</SelectOption>
                <SelectOption value="upload">Upload</SelectOption>
              </SelectInput>
            </div>
          </>
        ) : null}
      </FormSheet>
    </div>
  )
}

/// The server Files page: a file browser with upload, download, rename,
/// permissions, delete, and the file tools.
export function FilesPage({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const [uploading, setUploading] = useState(false)
  const [uploadPath, setUploadPath] = useState("")
  const [uploadContent, setUploadContent] = useState("")
  const [uploadPermissions, setUploadPermissions] = useState("0644")
  const [renaming, setRenaming] = useState(false)
  const [renameFrom, setRenameFrom] = useState("")
  const [renameTo, setRenameTo] = useState("")
  const [chmoding, setChmoding] = useState(false)
  const [chmodPath, setChmodPath] = useState("")
  const [chmodMode, setChmodMode] = useState("0644")
  const [deleting, setDeleting] = useState<FileEntryView | null>(null)
  const [downloaded, setDownloaded] = useState<DownloadedFileView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "files"],
    })
  }

  const upload = useMutation({
    mutationFn: async () => {
      await uploadServerFile({
        path: { id: serverId },
        body: {
          path: uploadPath,
          content: uploadContent,
          permissions: uploadPermissions,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setUploading(false)
      setUploadPath("")
      setUploadContent("")
      setUploadPermissions("0644")
      invalidate()
    },
  })

  const remove = useMutation({
    mutationFn: async (target: string) => {
      await deleteServerFile({
        path: { id: serverId, path: target },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDeleting(null)
      invalidate()
    },
  })

  const rename = useMutation({
    mutationFn: async () => {
      await renameServerFile({
        path: { id: serverId },
        body: { path: renameFrom, new_path: renameTo },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setRenaming(false)
      setRenameFrom("")
      setRenameTo("")
      invalidate()
    },
  })

  const chmod = useMutation({
    mutationFn: async () => {
      await chmodServerFile({
        path: { id: serverId },
        body: { path: chmodPath, permissions: chmodMode },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setChmoding(false)
      setChmodPath("")
      setChmodMode("0644")
      invalidate()
    },
  })

  const download = useMutation({
    mutationFn: async (target: string) => {
      const { data } = await downloadServerFile({
        path: { id: serverId },
        query: { path: target },
        throwOnError: true,
      })

      return data ?? null
    },
    onSuccess: (data) => {
      setDownloaded(data)
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, FileEntryView>[]>(
    () => [
      {
        id: "path",
        header: ({ column }) => (
          <DataGridColumnHeader title="Path" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.path}</span>
        ),
        minSize: 180,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.is_dir ? "directory" : (row.original.kind ?? "file"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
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
        id: "permissions",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Permissions"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.permissions,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  if (!access.can("file.read")) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Files"
          description="Browse and manage files on this server."
        />
        <EmptyState
          icon={Lock}
          title="File access required"
          description="You do not have permission to view this server's files."
        />
      </div>
    )
  }

  const actions: ResourceTableAction[] = []
  if (access.can("file.create")) {
    actions.push({
      label: "Upload file",
      icon: Upload,
      onClick: () => {
        setUploadPath("")
        setUploadContent("")
        setUploadPermissions("0644")
        setUploading(true)
      },
    })
  }
  if (access.can("file.update")) {
    actions.push({
      label: "Rename",
      icon: Pencil,
      onClick: () => {
        setRenameFrom("")
        setRenameTo("")
        setRenaming(true)
      },
    })
    actions.push({
      label: "Change permissions",
      icon: Settings2,
      onClick: () => {
        setChmodPath("")
        setChmodMode("0644")
        setChmoding(true)
      },
    })
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Files"
        description="Browse and manage files on this server."
      />
      <ErrorAlert
        error={
          upload.error ??
          remove.error ??
          rename.error ??
          chmod.error ??
          download.error
        }
      />
      <ResourceTable
        title="Files"
        description="Files and directories inside the server root."
        columns={columns}
        getRowId={(entry) => entry.path}
        getRowLabel={(entry) => entry.path}
        queryKey={["server", serverId, "files"]}
        query={(request) =>
          fetchPage<FileEntryView>(`/api/v1/servers/${serverId}/files`, request)
        }
        searchPlaceholder="Search files…"
        filters={[
          { key: "path", label: "Path", type: "text" },
          { key: "name", label: "Name", type: "text" },
          { key: "kind", label: "Kind", type: "text" },
          { key: "size_bytes", label: "Size", type: "number" },
          { key: "permissions", label: "Permissions", type: "text" },
        ]}
        empty="This directory is empty."
        actions={actions.length > 0 ? actions : undefined}
        rowActions={(entry) => {
          const rowActions: RowAction[] = []
          if (!entry.is_dir) {
            rowActions.push({
              label: "Download",
              icon: Download,
              disabled: download.isPending,
              onSelect: () => download.mutate(entry.path),
            })
          }
          if (access.can("file.delete")) {
            rowActions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: remove.isPending,
              onSelect: () => setDeleting(entry),
            })
          }
          return rowActions
        }}
      />

      {downloaded ? (
        <Surface className="flex flex-col gap-2 p-4">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-medium">
              Downloaded {downloaded.path}
            </h2>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => setDownloaded(null)}
            >
              Close
            </Button>
          </div>
          <pre className="max-h-64 overflow-auto text-xs">
            {downloaded.content ?? "Binary file content is not shown."}
          </pre>
        </Surface>
      ) : null}

      <ServerFileTools server={{ id: serverId }} onChanged={invalidate} />

      <FormSheet
        open={uploading}
        onOpenChange={setUploading}
        title="Upload file"
        description="Write a file inside the server root."
        submitLabel="Upload"
        pending={upload.isPending}
        error={upload.error}
        onSubmit={() => upload.mutate()}
      >
        <Field
          id="file-path"
          label="Path"
          value={uploadPath}
          onChange={setUploadPath}
          required
        />
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="file-content">Content</Label>
          <Textarea
            id="file-content"
            required
            value={uploadContent}
            onChange={(event) => setUploadContent(event.target.value)}
          />
        </div>
        <Field
          id="file-permissions"
          label="Permissions"
          value={uploadPermissions}
          onChange={setUploadPermissions}
        />
      </FormSheet>

      <FormSheet
        open={renaming}
        onOpenChange={setRenaming}
        title="Rename"
        description="Rename or move one path inside the server root."
        submitLabel="Rename"
        pending={rename.isPending}
        error={rename.error}
        onSubmit={() => rename.mutate()}
      >
        <Field
          id="rename-from"
          label="From"
          value={renameFrom}
          onChange={setRenameFrom}
          required
        />
        <Field
          id="rename-to"
          label="To"
          value={renameTo}
          onChange={setRenameTo}
          required
        />
      </FormSheet>

      <FormSheet
        open={chmoding}
        onOpenChange={setChmoding}
        title="Change permissions"
        description="Set the permission bits for one path."
        submitLabel="Change permissions"
        pending={chmod.isPending}
        error={chmod.error}
        onSubmit={() => chmod.mutate()}
      >
        <Field
          id="chmod-path"
          label="Path"
          value={chmodPath}
          onChange={setChmodPath}
          required
        />
        <Field
          id="chmod-mode"
          label="Permissions"
          value={chmodMode}
          onChange={setChmodMode}
          required
        />
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete file</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.path}? This action cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate(deleting.path)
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
