import { useState } from "react"
import {
  compressServerFiles,
  copyServerFile,
  createServerDirectory,
  createSignedFileUrl,
  decompressServerFile,
  type FileEntryView,
  pullServerFile,
  searchServerFiles,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useText,
} from "@/features/admin/kit"
import { useServerAccess } from "@/features/servers/access"
import { errorMessage } from "@/features/sessions/hooks"

function splitSources(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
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
  const [searchPath, setSearchPath] = useText()
  const [searchPattern, setSearchPattern] = useText()
  const [results, setResults] = useState<FileEntryView[]>([])
  const [directoryPath, setDirectoryPath] = useText()
  const [copyFrom, setCopyFrom] = useText()
  const [copyTo, setCopyTo] = useText()
  const [compressSources, setCompressSources] = useText()
  const [compressDestination, setCompressDestination] = useText()
  const [compressFormat, setCompressFormat] = useText("tar.gz")
  const [decompressSource, setDecompressSource] = useText()
  const [decompressDestination, setDecompressDestination] = useText()
  const [pullUrl, setPullUrl] = useText()
  const [pullDirectory, setPullDirectory] = useText()
  const [pullFilename, setPullFilename] = useText()
  const [pullHeader, setPullHeader] = useText()
  const [signedPath, setSignedPath] = useText()
  const [signedAction, setSignedAction] = useText("download")
  const [signedUrl, setSignedUrl] = useState("")

  const invalidate = [["server", server.id, "files"]]
  const search = useAction(async () => {
    const { data } = await searchServerFiles({
      path: { id: server.id },
      query: {
        path: searchPath.trim() === "" ? undefined : searchPath.trim(),
        pattern: searchPattern,
      },
      throwOnError: true,
    })
    setResults(data ?? [])
  }, invalidate)
  const makeDirectory = useAction(async () => {
    await createServerDirectory({
      path: { id: server.id },
      body: { path: directoryPath },
      throwOnError: true,
    })
    onChanged?.()
  }, invalidate)
  const copy = useAction(async () => {
    await copyServerFile({
      path: { id: server.id },
      body: { path: copyFrom, new_path: copyTo },
      throwOnError: true,
    })
    onChanged?.()
  }, invalidate)
  const compress = useAction(async () => {
    await compressServerFiles({
      path: { id: server.id },
      body: {
        sources: splitSources(compressSources),
        destination: compressDestination,
        format: compressFormat,
      },
      throwOnError: true,
    })
    onChanged?.()
  }, invalidate)
  const decompress = useAction(async () => {
    await decompressServerFile({
      path: { id: server.id },
      body: {
        source: decompressSource,
        destination: decompressDestination,
      },
      throwOnError: true,
    })
    onChanged?.()
  }, invalidate)
  const pull = useAction(async () => {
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
    onChanged?.()
  }, invalidate)
  const signed = useAction(async () => {
    const { data } = await createSignedFileUrl({
      path: { id: server.id },
      body: { action: signedAction, path: signedPath },
      throwOnError: true,
    })
    setSignedUrl(data?.url ?? "")
  }, invalidate)

  const failure =
    search.error ??
    makeDirectory.error ??
    copy.error ??
    compress.error ??
    decompress.error ??
    pull.error ??
    signed.error

  return (
    <Section
      title="File tools"
      description="Search, directories, copy, archives, remote pull, and signed URLs."
      error={failure}
    >
      <FormRow
        submit="Search files"
        pending={search.isPending}
        onSubmit={() => search.mutate(undefined)}
      >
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
      </FormRow>
      {results.length > 0 ? (
        <DataTable
          rows={results}
          rowKey={(row) => row.path}
          columns={[
            { header: "Path", render: (row) => row.path },
            { header: "Kind", render: (row) => row.kind },
            { header: "Size", render: (row) => row.size_bytes },
          ]}
        />
      ) : null}

      {access.can("file.create") ? (
        <FormRow
          submit="Create directory"
          pending={makeDirectory.isPending}
          onSubmit={() => makeDirectory.mutate(undefined)}
        >
          <Field
            id="file-directory-path"
            label="Directory path"
            value={directoryPath}
            onChange={setDirectoryPath}
            required
          />
        </FormRow>
      ) : null}

      {access.can("file.create") ? (
        <FormRow
          submit="Copy"
          pending={copy.isPending}
          onSubmit={() => copy.mutate(undefined)}
        >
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
        </FormRow>
      ) : null}

      {access.can("file.archive") ? (
        <>
          <FormRow
            submit="Compress"
            pending={compress.isPending}
            onSubmit={() => compress.mutate(undefined)}
          >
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
          </FormRow>

          <FormRow
            submit="Decompress"
            pending={decompress.isPending}
            onSubmit={() => decompress.mutate(undefined)}
          >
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
          </FormRow>
        </>
      ) : null}

      {access.can("file.create") ? (
        <FormRow
          submit="Pull URL"
          pending={pull.isPending}
          onSubmit={() => pull.mutate(undefined)}
        >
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
        </FormRow>
      ) : null}

      <FormRow
        submit="Create signed URL"
        pending={signed.isPending}
        onSubmit={() => signed.mutate(undefined)}
      >
        <Field
          id="file-signed-path"
          label="Path"
          value={signedPath}
          onChange={setSignedPath}
          required
        />
        <div className="flex flex-col gap-1.5">
          <label htmlFor="file-signed-action" className="text-sm font-medium">
            Action
          </label>
          <SelectInput
            id="file-signed-action"
            value={signedAction}
            onChange={setSignedAction}
            className="w-40"
          >
            <SelectOption value="download">Download</SelectOption>
            <SelectOption value="upload">Upload</SelectOption>
          </SelectInput>
        </div>
      </FormRow>
      {signedUrl ? (
        <p role="status" className="text-xs break-all text-muted-foreground">
          {signedUrl}
        </p>
      ) : null}
      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => {
          setResults([])
          setSignedUrl("")
        }}
      >
        Clear results
      </Button>
    </Section>
  )
}
