import { useState } from "react"
import {
  createDatabaseHost,
  type DatabaseHostView,
  deleteDatabaseHost,
  listDatabaseHosts,
  updateDatabaseHost,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"

function splitNodes(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

/// Database hosts where servers' databases are provisioned.
export function DatabaseHostsScreen() {
  const account = useSession().data
  const { t } = useTranslation()
  const canCreate = account ? hasPermission(account, "database create") : false
  const canUpdate = account ? hasPermission(account, "database update") : false
  const canDelete = account ? hasPermission(account, "database delete") : false

  const [name, setName] = useText()
  const [hostname, setHostname] = useText()
  const [port, setPort] = useText("3306")
  const [username, setUsername] = useText()
  const [password, setPassword] = useText()
  const [maxDatabases, setMaxDatabases] = useText("0")
  const [nodes, setNodes] = useText()
  const [selectedHostId, setSelectedHostId] = useState<string | null>(null)
  const [editName, setEditName] = useText()
  const [editHostname, setEditHostname] = useText()
  const [editPort, setEditPort] = useText("3306")
  const [editUsername, setEditUsername] = useText()
  const [editPassword, setEditPassword] = useText()
  const [editMaxDatabases, setEditMaxDatabases] = useText("0")
  const [editNodes, setEditNodes] = useText()
  const hosts = useList(["admin", "database-hosts"], async () => {
    const { data } = await listDatabaseHosts({ throwOnError: true })

    return data?.data ?? []
  })
  const selected = (hosts.data ?? []).find((host) => host.id === selectedHostId)

  const invalidate = [["admin", "database-hosts"]]
  const create = useAction(async () => {
    await createDatabaseHost({
      body: {
        name,
        hostname: hostname.trim(),
        port: Number(port),
        username,
        password,
        max_databases: Number(maxDatabases),
        nodes: splitNodes(nodes),
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (id: string) => deleteDatabaseHost({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const update = useAction(async () => {
    if (selectedHostId === null) {
      return
    }
    await updateDatabaseHost({
      path: { id: selectedHostId },
      body: {
        name: editName,
        hostname: editHostname.trim(),
        port: Number(editPort),
        username: editUsername,
        password: editPassword.trim() === "" ? undefined : editPassword,
        max_databases: Number(editMaxDatabases),
        nodes: splitNodes(editNodes),
      },
      throwOnError: true,
    })
  }, invalidate)

  function startEdit(host: DatabaseHostView) {
    setSelectedHostId(host.id)
    setEditName(host.name)
    setEditHostname(host.hostname)
    setEditPort(String(host.port))
    setEditUsername(host.username)
    setEditPassword("")
    setEditMaxDatabases(String(host.max_databases))
    setEditNodes(host.nodes.join(", "))
  }

  const failure = hosts.error ?? create.error ?? remove.error ?? update.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.databases.title")}
        description={t("admin.databases.description")}
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {canCreate ? (
        <Section title={t("admin.databases.createHost")} error={create.error}>
          <FormRow
            submit={t("admin.databases.createHostSubmit")}
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <Field
              id="db-host-name"
              label={t("common.name")}
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="db-host-hostname"
              label={t("common.hostname")}
              value={hostname}
              onChange={setHostname}
              required
            />
            <Field
              id="db-host-port"
              label={t("common.port")}
              type="number"
              value={port}
              onChange={setPort}
              required
            />
            <Field
              id="db-host-username"
              label={t("admin.databases.adminUsername")}
              value={username}
              onChange={setUsername}
              required
            />
            <Field
              id="db-host-password"
              label={t("admin.databases.adminPassword")}
              type="password"
              value={password}
              onChange={setPassword}
              required
            />
            <Field
              id="db-host-max"
              label={t("admin.databases.maxDatabasesZero")}
              type="number"
              value={maxDatabases}
              onChange={setMaxDatabases}
            />
            <Field
              id="db-host-nodes"
              label={t("admin.databases.nodeIds")}
              value={nodes}
              onChange={setNodes}
            />
          </FormRow>
        </Section>
      ) : null}

      <Section title={t("admin.databases.hosts")} error={hosts.error}>
        <DataTable
          rows={hosts.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.address"),
              render: (row) => `${row.hostname}:${row.port}`,
            },
            {
              header: t("admin.databases.user"),
              render: (row) => row.username,
            },
            {
              header: t("admin.databases.databases"),
              render: (row) =>
                t("admin.databases.count", {
                  count: row.database_count,
                  limit:
                    row.max_databases === 0
                      ? t("common.unlimited")
                      : row.max_databases,
                }),
            },
            {
              header: t("common.status"),
              render: (row) =>
                row.full ? (
                  <Badge variant="destructive">
                    {t("admin.databases.full")}
                  </Badge>
                ) : (
                  <Badge variant="secondary">
                    {t("admin.databases.available")}
                  </Badge>
                ),
            },
            {
              header: t("admin.mounts.nodes"),
              render: (row) =>
                row.nodes.join(", ") || t("admin.databases.global"),
            },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  {canUpdate ? (
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => startEdit(row)}
                    >
                      {t("common.edit")}
                    </Button>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      {t("common.delete")}
                    </Button>
                  ) : null}
                </span>
              ),
            },
          ]}
        />
      </Section>

      {selected && canUpdate ? (
        <Section
          title={t("admin.databases.edit", { name: selected.name })}
          error={update.error}
        >
          <FormRow
            submit={t("admin.databases.saveHost")}
            pending={update.isPending}
            onSubmit={() => update.mutate(undefined)}
          >
            <Field
              id="db-host-edit-name"
              label={t("common.name")}
              value={editName}
              onChange={setEditName}
              required
            />
            <Field
              id="db-host-edit-hostname"
              label={t("common.hostname")}
              value={editHostname}
              onChange={setEditHostname}
              required
            />
            <Field
              id="db-host-edit-port"
              label={t("common.port")}
              type="number"
              value={editPort}
              onChange={setEditPort}
              required
            />
            <Field
              id="db-host-edit-username"
              label={t("admin.databases.adminUsername")}
              value={editUsername}
              onChange={setEditUsername}
              required
            />
            <Field
              id="db-host-edit-password"
              label={t("admin.databases.newPassword")}
              type="password"
              value={editPassword}
              onChange={setEditPassword}
            />
            <Field
              id="db-host-edit-max"
              label={t("admin.databases.maxDatabases")}
              type="number"
              value={editMaxDatabases}
              onChange={setEditMaxDatabases}
            />
            <Field
              id="db-host-edit-nodes"
              label={t("admin.databases.nodeIds")}
              value={editNodes}
              onChange={setEditNodes}
            />
          </FormRow>
        </Section>
      ) : null}
    </div>
  )
}
