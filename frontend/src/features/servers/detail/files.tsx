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
import { useTranslation } from "@/lib/i18n"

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
  const { t } = useTranslation()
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
    setResults(data?.data ?? [])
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
      title={t("servers.files.title")}
      description={t("servers.files.description")}
      error={failure}
    >
      <FormRow
        submit={t("servers.files.searchFiles")}
        pending={search.isPending}
        onSubmit={() => search.mutate(undefined)}
      >
        <Field
          id="file-search-path"
          label={t("servers.files.searchRoot")}
          value={searchPath}
          onChange={setSearchPath}
        />
        <Field
          id="file-search-pattern"
          label={t("servers.files.pattern")}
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
            { header: t("common.path"), render: (row) => row.path },
            { header: t("common.kind"), render: (row) => row.kind },
            { header: t("common.size"), render: (row) => row.size_bytes },
          ]}
        />
      ) : null}

      {access.can("file.create") ? (
        <FormRow
          submit={t("servers.files.createDirectory")}
          pending={makeDirectory.isPending}
          onSubmit={() => makeDirectory.mutate(undefined)}
        >
          <Field
            id="file-directory-path"
            label={t("servers.files.directoryPath")}
            value={directoryPath}
            onChange={setDirectoryPath}
            required
          />
        </FormRow>
      ) : null}

      {access.can("file.create") ? (
        <FormRow
          submit={t("servers.files.copy")}
          pending={copy.isPending}
          onSubmit={() => copy.mutate(undefined)}
        >
          <Field
            id="file-copy-from"
            label={t("common.from")}
            value={copyFrom}
            onChange={setCopyFrom}
            required
          />
          <Field
            id="file-copy-to"
            label={t("common.to")}
            value={copyTo}
            onChange={setCopyTo}
            required
          />
        </FormRow>
      ) : null}

      {access.can("file.archive") ? (
        <>
          <FormRow
            submit={t("servers.files.compress")}
            pending={compress.isPending}
            onSubmit={() => compress.mutate(undefined)}
          >
            <Field
              id="file-compress-sources"
              label={t("servers.files.sources")}
              value={compressSources}
              onChange={setCompressSources}
              required
            />
            <Field
              id="file-compress-destination"
              label={t("servers.files.archivePath")}
              value={compressDestination}
              onChange={setCompressDestination}
              required
            />
            <Field
              id="file-compress-format"
              label={t("common.format")}
              value={compressFormat}
              onChange={setCompressFormat}
              required
            />
          </FormRow>

          <FormRow
            submit={t("servers.files.decompress")}
            pending={decompress.isPending}
            onSubmit={() => decompress.mutate(undefined)}
          >
            <Field
              id="file-decompress-source"
              label={t("servers.files.archivePath")}
              value={decompressSource}
              onChange={setDecompressSource}
              required
            />
            <Field
              id="file-decompress-destination"
              label={t("servers.files.destinationDirectory")}
              value={decompressDestination}
              onChange={setDecompressDestination}
              required
            />
          </FormRow>
        </>
      ) : null}

      {access.can("file.create") ? (
        <FormRow
          submit={t("servers.files.pullUrl")}
          pending={pull.isPending}
          onSubmit={() => pull.mutate(undefined)}
        >
          <Field
            id="file-pull-url"
            label={t("servers.files.url")}
            value={pullUrl}
            onChange={setPullUrl}
            required
          />
          <Field
            id="file-pull-directory"
            label={t("servers.files.directory")}
            value={pullDirectory}
            onChange={setPullDirectory}
            required
          />
          <Field
            id="file-pull-filename"
            label={t("servers.files.filename")}
            value={pullFilename}
            onChange={setPullFilename}
            required
          />
          <Field
            id="file-pull-header"
            label={t("servers.files.header")}
            value={pullHeader}
            onChange={setPullHeader}
          />
        </FormRow>
      ) : null}

      <FormRow
        submit={t("servers.files.createSignedUrl")}
        pending={signed.isPending}
        onSubmit={() => signed.mutate(undefined)}
      >
        <Field
          id="file-signed-path"
          label={t("common.path")}
          value={signedPath}
          onChange={setSignedPath}
          required
        />
        <div className="flex flex-col gap-1.5">
          <label htmlFor="file-signed-action" className="text-sm font-medium">
            {t("common.action")}
          </label>
          <SelectInput
            id="file-signed-action"
            value={signedAction}
            onChange={setSignedAction}
            className="w-40"
          >
            <SelectOption value="download">
              {t("servers.files.download")}
            </SelectOption>
            <SelectOption value="upload">
              {t("servers.files.upload")}
            </SelectOption>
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
        {t("servers.files.clearResults")}
      </Button>
    </Section>
  )
}
