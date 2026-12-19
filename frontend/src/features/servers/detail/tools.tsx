import { useState } from "react"
import type { ServerView } from "@/client"
import {
  chmodServerFile,
  deleteServerFile,
  deployCompose,
  generateSftpCredentials,
  getServerVncKeymap,
  installApplication,
  listContainerImages,
  listContainers,
  listInstalledApplications,
  listInstallers,
  listServerConsoleSessions,
  listServerFiles,
  openTerminal,
  removeContainer,
  renameServerFile,
  runContainer,
  setContainerRestartPolicy,
  setServerVncKeymap,
  setServerVncPassword,
  startContainer,
  stopContainer,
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
import { useServerAccess } from "@/features/servers/access"
import { keys } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { ServerFileTools } from "./files"

/// Docker and Podman containers on a server.
export function ContainersTab({ server }: { server: ServerView }) {
  const { t } = useTranslation()
  const containers = useList(["server", server.id, "containers"], async () => {
    const { data } = await listContainers({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const images = useList(
    ["server", server.id, "container-images"],
    async () => {
      const { data } = await listContainerImages({
        path: { id: server.id },
        throwOnError: true,
      })

      return data?.data ?? []
    },
  )
  const invalidate = [["server", server.id, "containers"]]

  const start = useAction(
    (container: string) =>
      startContainer({
        path: { id: server.id, container },
        throwOnError: true,
      }),
    invalidate,
  )
  const stop = useAction(
    (container: string) =>
      stopContainer({
        path: { id: server.id, container },
        throwOnError: true,
      }),
    invalidate,
  )
  const remove = useAction(
    (container: string) =>
      removeContainer({
        path: { id: server.id, container },
        throwOnError: true,
      }),
    invalidate,
  )
  const setPolicy = useAction(
    (input: { container: string; policy: string }) =>
      setContainerRestartPolicy({
        path: { id: server.id, container: input.container },
        body: { policy: input.policy },
        throwOnError: true,
      }),
    invalidate,
  )

  const [name, setName] = useText()
  const [image, setImage] = useText()
  const [cores, setCores] = useText("1")
  const [memory, setMemory] = useText("256")
  const [restartPolicy, setRestartPolicy] = useText("unless-stopped")
  const run = useAction(async () => {
    await runContainer({
      path: { id: server.id },
      body: {
        name,
        image,
        cores: Number(cores),
        memory_mb: Number(memory),
        restart_policy: restartPolicy,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [compose, setCompose] = useText()
  const [composeName, setComposeName] = useText()
  const deploy = useAction(async () => {
    await deployCompose({
      path: { id: server.id },
      body: { compose, ...(composeName === "" ? {} : { name: composeName }) },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <Section
        title={t("servers.tools.containers")}
        error={
          containers.error ??
          start.error ??
          stop.error ??
          remove.error ??
          setPolicy.error ??
          run.error ??
          deploy.error
        }
      >
        <FormRow
          submit={t("servers.tools.runContainer")}
          pending={run.isPending}
          onSubmit={() => run.mutate(undefined)}
        >
          <Field
            id="container-name"
            label={t("common.name")}
            value={name}
            onChange={setName}
            required
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput id="container-image" value={image} onChange={setImage}>
              <SelectOption value="">
                {t("servers.tools.pickImage")}
              </SelectOption>
              {(images.data ?? []).map((value) => (
                <SelectOption key={value} value={value}>
                  {value}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="container-cores"
            label={t("common.cores")}
            type="number"
            value={cores}
            onChange={setCores}
            required
          />
          <Field
            id="container-memory"
            label={t("servers.lifecycle.memoryMb")}
            type="number"
            value={memory}
            onChange={setMemory}
            required
          />
          <Field
            id="container-restart"
            label={t("servers.tools.restartPolicy")}
            value={restartPolicy}
            onChange={setRestartPolicy}
          />
        </FormRow>

        <DataTable
          rows={containers.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.image"), render: (row) => row.image },
            { header: t("common.status"), render: (row) => row.status },
            { header: t("common.cores"), render: (row) => row.cores },
            { header: t("common.memory"), render: (row) => row.memory_mb },
            {
              header: t("servers.tools.restart"),
              render: (row) => row.restart_policy,
            },
            {
              header: "",
              render: (row) => (
                <span className="flex gap-1">
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={start.isPending}
                    onClick={() => start.mutate(row.name)}
                  >
                    {t("servers.tools.start")}
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={stop.isPending}
                    onClick={() => stop.mutate(row.name)}
                  >
                    {t("servers.tools.stop")}
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={setPolicy.isPending}
                    onClick={() =>
                      setPolicy.mutate({
                        container: row.name,
                        policy:
                          row.restart_policy === "always" ? "no" : "always",
                      })
                    }
                  >
                    {t("servers.tools.toggleRestart")}
                  </Button>
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={remove.isPending}
                    onClick={() => remove.mutate(row.name)}
                  >
                    {t("common.remove")}
                  </Button>
                </span>
              ),
            },
          ]}
        />
      </Section>

      <Section title={t("servers.tools.compose")} error={deploy.error}>
        <FormRow
          submit={t("servers.tools.deployCompose")}
          pending={deploy.isPending}
          onSubmit={() => deploy.mutate(undefined)}
        >
          <Field
            id="compose-name"
            label={t("servers.tools.projectName")}
            value={composeName}
            onChange={setComposeName}
          />
          <Field
            id="compose-yaml"
            label={t("servers.tools.composeYaml")}
            value={compose}
            onChange={setCompose}
            required
          />
        </FormRow>
      </Section>
    </div>
  )
}

/// The file browser and file tools of a server.
export function FilesTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const files = useList(
    ["server", server.id, "files"],
    async () => {
      const { data } = await listServerFiles({
        path: { id: server.id },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    access.can("file.read"),
  )

  const invalidate = [["server", server.id, "files"]]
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

  return (
    <div className="flex flex-col gap-4">
      {access.can("file.read") ? (
        <Section
          title={t("servers.tools.files")}
          error={
            files.error ??
            upload.error ??
            remove.error ??
            rename.error ??
            chmod.error
          }
        >
          {access.can("file.create") ? (
            <FormRow
              submit={t("servers.tools.uploadFile")}
              pending={upload.isPending}
              onSubmit={() => upload.mutate(undefined)}
            >
              <Field
                id="file-path"
                label={t("common.path")}
                value={path}
                onChange={setPath}
                required
              />
              <Field
                id="file-content"
                label={t("servers.tools.content")}
                value={content}
                onChange={setContent}
                required
              />
              <Field
                id="file-permissions"
                label={t("common.permissions")}
                value={permissions}
                onChange={setPermissions}
              />
            </FormRow>
          ) : null}
          {access.can("file.update") ? (
            <>
              <FormRow
                submit={t("servers.tools.rename")}
                pending={rename.isPending}
                onSubmit={() => rename.mutate(undefined)}
              >
                <Field
                  id="rename-from"
                  label={t("common.from")}
                  value={renameFrom}
                  onChange={setRenameFrom}
                  required
                />
                <Field
                  id="rename-to"
                  label={t("common.to")}
                  value={renameTo}
                  onChange={setRenameTo}
                  required
                />
              </FormRow>
              <FormRow
                submit={t("servers.tools.changePermissions")}
                pending={chmod.isPending}
                onSubmit={() => chmod.mutate(undefined)}
              >
                <Field
                  id="chmod-path"
                  label={t("common.path")}
                  value={chmodPath}
                  onChange={setChmodPath}
                  required
                />
                <Field
                  id="chmod-mode"
                  label={t("common.permissions")}
                  value={chmodMode}
                  onChange={setChmodMode}
                  required
                />
              </FormRow>
            </>
          ) : null}
          <DataTable
            rows={files.data ?? []}
            rowKey={(row) => row.path}
            columns={[
              { header: t("common.path"), render: (row) => row.path },
              {
                header: t("common.kind"),
                render: (row) =>
                  row.is_dir
                    ? t("servers.tools.directory")
                    : t("servers.tools.file"),
              },
              { header: t("common.size"), render: (row) => row.size_bytes },
              {
                header: t("common.permissions"),
                render: (row) => row.permissions,
              },
              {
                header: "",
                render: (row) =>
                  access.can("file.delete") ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.path)}
                    >
                      {t("common.delete")}
                    </Button>
                  ) : null,
              },
            ]}
          />
        </Section>
      ) : null}

      {access.can("file.read") ? <ServerFileTools server={server} /> : null}
    </div>
  )
}

/// The web terminal, SFTP credentials, and installers.
export function ToolsTab({ server }: { server: ServerView }) {
  const { t } = useTranslation()
  const access = useServerAccess()
  const installers = useList(
    ["resource", "installers"],
    async () => {
      const { data } = await listInstallers({ throwOnError: true })

      return data?.data ?? []
    },
    access.can("control.start"),
  )
  const installed = useList(
    ["server", server.id, "applications"],
    async () => {
      const { data } = await listInstalledApplications({
        path: { id: server.id },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    access.can("control.start"),
  )

  const invalidate = [
    ["server", server.id, "applications"],
    keys.server(server.id),
  ]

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
      {access.can("control.console") ? (
        <Section title={t("servers.tools.webTerminal")} error={openTerm.error}>
          <FormRow
            submit={t("servers.tools.openTerminal")}
            pending={openTerm.isPending}
            onSubmit={() => openTerm.mutate(undefined)}
          >
            <Field
              id="terminal-runtime"
              label={t("servers.tools.runtime")}
              value={terminalRuntime}
              onChange={setTerminalRuntime}
              required
            />
          </FormRow>
          {terminalSession !== "" ? (
            <p role="status" className="text-sm text-muted-foreground">
              {t("servers.tools.terminalOpened", { id: terminalSession })}
            </p>
          ) : null}
        </Section>
      ) : null}

      {access.can("file.sftp") ? (
        <Section title={t("servers.tools.sftp")} error={generateSftp.error}>
          <Button
            variant="outline"
            disabled={generateSftp.isPending}
            onClick={() => generateSftp.mutate(undefined)}
          >
            {t("servers.tools.generateSftp")}
          </Button>
          {sftp !== "" ? (
            <p
              role="status"
              className="text-xs break-all text-muted-foreground"
            >
              {sftp}
            </p>
          ) : null}
        </Section>
      ) : null}

      {access.can("control.start") ? (
        <Section
          title={t("servers.tools.installers")}
          error={installers.error ?? install.error ?? installed.error}
        >
          <FormRow
            submit={t("servers.tools.install")}
            pending={install.isPending}
            onSubmit={() => install.mutate(undefined)}
          >
            <div className="flex flex-col gap-1.5">
              <SelectInput
                id="installer-pick"
                value={installer}
                onChange={setInstaller}
              >
                <SelectOption value="">
                  {t("servers.tools.pickInstaller")}
                </SelectOption>
                {(installers.data ?? []).map((item) => (
                  <SelectOption key={item.id} value={item.name}>
                    {item.name} ({item.kind})
                  </SelectOption>
                ))}
              </SelectInput>
            </div>
            <Field
              id="installer-os"
              label={t("servers.tools.os")}
              value={os}
              onChange={setOs}
              required
            />
          </FormRow>
          <DataTable
            rows={installed.data ?? []}
            rowKey={(row) => row.installer}
            columns={[
              {
                header: t("servers.tools.installer"),
                render: (row) => row.installer,
              },
              {
                header: t("common.details"),
                render: (row) =>
                  Object.entries(row.details)
                    .map(([key, value]) => `${key}=${value}`)
                    .join(", "),
              },
            ]}
          />
        </Section>
      ) : null}
    </div>
  )
}

/// Console settings: VNC keymap and password, and recorded sessions.
export function ConsoleSettingsTab({ server }: { server: ServerView }) {
  const { t } = useTranslation()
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

      return data?.data ?? []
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
      <Section
        title={t("servers.tools.vncKeymap")}
        error={keymap.error ?? saveKeymap.error}
      >
        <p className="text-sm text-muted-foreground">
          {t("servers.tools.currentKeymap", {
            keymap: keymap.data?.[0]?.keymap ?? server.vnc_keymap,
          })}
        </p>
        <FormRow
          submit={t("servers.tools.saveKeymap")}
          pending={saveKeymap.isPending}
          onSubmit={() => saveKeymap.mutate(undefined)}
        >
          <Field
            id="vnc-keymap"
            label={t("servers.tools.keymap")}
            value={nextKeymap}
            onChange={setNextKeymap}
            required
          />
        </FormRow>
      </Section>

      <Section
        title={t("servers.tools.vncPassword")}
        error={savePassword.error}
      >
        <FormRow
          submit={t("servers.tools.setVncPassword")}
          pending={savePassword.isPending}
          onSubmit={() => savePassword.mutate(undefined)}
        >
          <Field
            id="vnc-password"
            label={t("servers.tools.password")}
            type="password"
            value={password}
            onChange={setPassword}
            required
          />
        </FormRow>
      </Section>

      <Section
        title={t("servers.tools.consoleSessions")}
        error={sessions.error}
      >
        <DataTable
          rows={sessions.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.host"), render: (row) => row.host },
            { header: t("common.port"), render: (row) => row.port },
            { header: t("servers.tools.keymap"), render: (row) => row.keymap },
            {
              header: t("servers.tools.duration"),
              render: (row) => `${row.duration_seconds}s`,
            },
            {
              header: t("servers.tools.started"),
              render: (row) => row.started_at,
            },
          ]}
        />
      </Section>
    </div>
  )
}
