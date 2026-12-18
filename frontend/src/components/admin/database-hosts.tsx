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
        title="Databases"
        description="Database hosts, their limits, credentials, and node associations."
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {canCreate ? (
        <Section title="Create database host" error={create.error}>
          <FormRow
            submit="Create host"
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <Field
              id="db-host-name"
              label="Name"
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="db-host-hostname"
              label="Hostname"
              value={hostname}
              onChange={setHostname}
              required
            />
            <Field
              id="db-host-port"
              label="Port"
              type="number"
              value={port}
              onChange={setPort}
              required
            />
            <Field
              id="db-host-username"
              label="Admin username"
              value={username}
              onChange={setUsername}
              required
            />
            <Field
              id="db-host-password"
              label="Admin password"
              type="password"
              value={password}
              onChange={setPassword}
              required
            />
            <Field
              id="db-host-max"
              label="Max databases (0 = unlimited)"
              type="number"
              value={maxDatabases}
              onChange={setMaxDatabases}
            />
            <Field
              id="db-host-nodes"
              label="Node ids (comma-separated)"
              value={nodes}
              onChange={setNodes}
            />
          </FormRow>
        </Section>
      ) : null}

      <Section title="Database hosts" error={hosts.error}>
        <DataTable
          rows={hosts.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Address",
              render: (row) => `${row.hostname}:${row.port}`,
            },
            { header: "User", render: (row) => row.username },
            {
              header: "Databases",
              render: (row) =>
                `${row.database_count} / ${row.max_databases === 0 ? "unlimited" : row.max_databases}`,
            },
            {
              header: "Status",
              render: (row) =>
                row.full ? (
                  <Badge variant="destructive">full</Badge>
                ) : (
                  <Badge variant="secondary">available</Badge>
                ),
            },
            {
              header: "Nodes",
              render: (row) => row.nodes.join(", ") || "global",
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
                      Edit
                    </Button>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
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

      {selected && canUpdate ? (
        <Section title={`Edit ${selected.name}`} error={update.error}>
          <FormRow
            submit="Save host"
            pending={update.isPending}
            onSubmit={() => update.mutate(undefined)}
          >
            <Field
              id="db-host-edit-name"
              label="Name"
              value={editName}
              onChange={setEditName}
              required
            />
            <Field
              id="db-host-edit-hostname"
              label="Hostname"
              value={editHostname}
              onChange={setEditHostname}
              required
            />
            <Field
              id="db-host-edit-port"
              label="Port"
              type="number"
              value={editPort}
              onChange={setEditPort}
              required
            />
            <Field
              id="db-host-edit-username"
              label="Admin username"
              value={editUsername}
              onChange={setEditUsername}
              required
            />
            <Field
              id="db-host-edit-password"
              label="New password (optional)"
              type="password"
              value={editPassword}
              onChange={setEditPassword}
            />
            <Field
              id="db-host-edit-max"
              label="Max databases"
              type="number"
              value={editMaxDatabases}
              onChange={setEditMaxDatabases}
            />
            <Field
              id="db-host-edit-nodes"
              label="Node ids (comma-separated)"
              value={editNodes}
              onChange={setEditNodes}
            />
          </FormRow>
        </Section>
      ) : null}
    </div>
  )
}
