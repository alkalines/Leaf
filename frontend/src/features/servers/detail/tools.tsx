import { useState } from "react"
import type { ServerView } from "@/client"
import {
  chmodServerFile,
  deleteServerFile,
  generateSftpCredentials,
  getServerVncKeymap,
  installApplication,
  listInstalledApplications,
  listInstallers,
  listServerConsoleSessions,
  listServerFiles,
  openTerminal,
  renameServerFile,
  setServerVncKeymap,
  setServerVncPassword,
  uploadServerFile,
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
  useList,
  useText,
} from "@/features/admin/kit"
import { keys } from "@/lib/api"

/// The file manager, web terminal, SFTP credentials, and installers.
export function ToolsPanel({ server }: { server: ServerView }) {
  const files = useList(["server", server.id, "files"], async () => {
    const { data } = await listServerFiles({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ?? []
  })
  const installers = useList(["resource", "installers"], async () => {
    const { data } = await listInstallers({ throwOnError: true })

    return data ?? []
  })
  const installed = useList(["server", server.id, "applications"], async () => {
    const { data } = await listInstalledApplications({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ?? []
  })

  const invalidate = [
    ["server", server.id, "files"],
    ["server", server.id, "applications"],
    keys.server(server.id),
  ]

  const [path, setPath] = useText()
  const [content, setContent] = useText()
  const [permissions, setPermissions] = useText("0644")
  const upload = useAction(async () => {
    await uploadServerFile({
      path: { id: server.id },
      body: { path, content, permissions },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (target: string) =>
      deleteServerFile({
        path: { id: server.id, path: target },
        throwOnError: true,
      }),
    invalidate,
  )
  const [renameFrom, setRenameFrom] = useText()
  const [renameTo, setRenameTo] = useText()
  const rename = useAction(async () => {
    await renameServerFile({
      path: { id: server.id },
      body: { path: renameFrom, new_path: renameTo },
      throwOnError: true,
    })
  }, invalidate)
  const [chmodPath, setChmodPath] = useText()
  const [chmodMode, setChmodMode] = useText("0644")
  const chmod = useAction(async () => {
    await chmodServerFile({
      path: { id: server.id },
      body: { path: chmodPath, permissions: chmodMode },
      throwOnError: true,
    })
  }, invalidate)

  const [terminalRuntime, setTerminalRuntime] = useText("shell")
  const [terminalSession, setTerminalSession] = useState("")
  const openTerm = useAction(async () => {
    const { data } = await openTerminal({
      path: { id: server.id },
      body: { runtime: terminalRuntime },
      throwOnError: true,
    })
    setTerminalSession(data?.id ?? "")
  }, invalidate)

  const [sftp, setSftp] = useState("")
  const generateSftp = useAction(async () => {
    const { data } = await generateSftpCredentials({
      path: { id: server.id },
      throwOnError: true,
    })
    setSftp(
      data
        ? `${data.username}@${server.id} password=${data.password} fingerprint=${data.fingerprint}`
        : "",
    )
  }, invalidate)

  const [installer, setInstaller] = useState("")
  const [os, setOs] = useText()
  const install = useAction(async () => {
    await installApplication({
      path: { id: server.id },
      body: { installer, os },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <Section
        title="Files"
        error={
          files.error ??
          upload.error ??
          remove.error ??
          rename.error ??
          chmod.error
        }
      >
        <FormRow
          submit="Upload file"
          pending={upload.isPending}
          onSubmit={() => upload.mutate(undefined)}
        >
          <Field
            id="file-path"
            label="Path"
            value={path}
            onChange={setPath}
            required
          />
          <Field
            id="file-content"
            label="Content"
            value={content}
            onChange={setContent}
            required
          />
          <Field
            id="file-permissions"
            label="Permissions"
            value={permissions}
            onChange={setPermissions}
          />
        </FormRow>
        <FormRow
          submit="Rename"
          pending={rename.isPending}
          onSubmit={() => rename.mutate(undefined)}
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
        </FormRow>
        <FormRow
          submit="Change permissions"
          pending={chmod.isPending}
          onSubmit={() => chmod.mutate(undefined)}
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
        </FormRow>
        <DataTable
          rows={files.data ?? []}
          rowKey={(row) => row.path}
          columns={[
            { header: "Path", render: (row) => row.path },
            {
              header: "Kind",
              render: (row) => (row.is_dir ? "directory" : "file"),
            },
            { header: "Size", render: (row) => row.size_bytes },
            { header: "Permissions", render: (row) => row.permissions },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(row.path)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section title="Web terminal" error={openTerm.error}>
        <FormRow
          submit="Open terminal"
          pending={openTerm.isPending}
          onSubmit={() => openTerm.mutate(undefined)}
        >
          <Field
            id="terminal-runtime"
            label="Runtime"
            value={terminalRuntime}
            onChange={setTerminalRuntime}
            required
          />
        </FormRow>
        {terminalSession !== "" ? (
          <p role="status" className="text-sm text-muted-foreground">
            Terminal session opened: {terminalSession}
          </p>
        ) : null}
      </Section>

      <Section title="SFTP" error={generateSftp.error}>
        <Button
          variant="outline"
          disabled={generateSftp.isPending}
          onClick={() => generateSftp.mutate(undefined)}
        >
          Generate SFTP credentials
        </Button>
        {sftp !== "" ? (
          <p role="status" className="text-xs break-all text-muted-foreground">
            {sftp}
          </p>
        ) : null}
      </Section>

      <Section
        title="Installers"
        error={installers.error ?? install.error ?? installed.error}
      >
        <FormRow
          submit="Install"
          pending={install.isPending}
          onSubmit={() => install.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="installer-pick"
              value={installer}
              onChange={setInstaller}
            >
              <SelectOption value="">Pick an installer</SelectOption>
              {(installers.data ?? []).map((item) => (
                <SelectOption key={item.id} value={item.name}>
                  {item.name} ({item.kind})
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="installer-os"
            label="OS"
            value={os}
            onChange={setOs}
            required
          />
        </FormRow>
        <DataTable
          rows={installed.data ?? []}
          rowKey={(row) => row.installer}
          columns={[
            { header: "Installer", render: (row) => row.installer },
            {
              header: "Details",
              render: (row) =>
                Object.entries(row.details)
                  .map(([key, value]) => `${key}=${value}`)
                  .join(", "),
            },
          ]}
        />
      </Section>
    </div>
  )
}

/// Console settings: VNC keymap and password, and recorded sessions.
export function ConsoleSettingsPanel({ server }: { server: ServerView }) {
  const keymap = useList(["server", server.id, "vnc-keymap"], async () => {
    const { data } = await getServerVncKeymap({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ? [data] : []
  })
  const sessions = useList(
    ["server", server.id, "console-sessions"],
    async () => {
      const { data } = await listServerConsoleSessions({
        path: { id: server.id },
        throwOnError: true,
      })

      return data ?? []
    },
  )
  const [nextKeymap, setNextKeymap] = useText("en-us")
  const saveKeymap = useAction(async () => {
    await setServerVncKeymap({
      path: { id: server.id },
      body: { keymap: nextKeymap },
      throwOnError: true,
    })
  }, [["server", server.id, "vnc-keymap"], keys.server(server.id)])
  const [password, setPassword] = useText()
  const savePassword = useAction(async () => {
    await setServerVncPassword({
      path: { id: server.id },
      body: { password },
      throwOnError: true,
    })
  }, [keys.server(server.id)])

  return (
    <div className="flex flex-col gap-4">
      <Section title="VNC keymap" error={keymap.error ?? saveKeymap.error}>
        <p className="text-sm text-muted-foreground">
          Current: {keymap.data?.[0]?.keymap ?? server.vnc_keymap}
        </p>
        <FormRow
          submit="Save keymap"
          pending={saveKeymap.isPending}
          onSubmit={() => saveKeymap.mutate(undefined)}
        >
          <Field
            id="vnc-keymap"
            label="Keymap"
            value={nextKeymap}
            onChange={setNextKeymap}
            required
          />
        </FormRow>
      </Section>

      <Section title="VNC password" error={savePassword.error}>
        <FormRow
          submit="Set VNC password"
          pending={savePassword.isPending}
          onSubmit={() => savePassword.mutate(undefined)}
        >
          <Field
            id="vnc-password"
            label="Password"
            type="password"
            value={password}
            onChange={setPassword}
            required
          />
        </FormRow>
      </Section>

      <Section title="Console sessions" error={sessions.error}>
        <DataTable
          rows={sessions.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Host", render: (row) => row.host },
            { header: "Port", render: (row) => row.port },
            { header: "Keymap", render: (row) => row.keymap },
            {
              header: "Duration",
              render: (row) => `${row.duration_seconds}s`,
            },
            { header: "Started", render: (row) => row.started_at },
          ]}
        />
      </Section>
    </div>
  )
}
