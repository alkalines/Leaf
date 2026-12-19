import { useState } from "react"
import type { ServerView } from "@/client"
import {
  createServerDatabase,
  deleteServerDatabase,
  listServerDatabases,
  rotateServerDatabasePassword,
} from "@/client"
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
import { useServerAccess } from "@/features/servers/access"
import { useTranslation } from "@/lib/i18n"

/// Databases provisioned for one server on its database hosts.
export function DatabasesTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const [name, setName] = useText()
  const [remote, setRemote] = useText("%")
  const [maxConnections, setMaxConnections] = useText()
  const [host, setHost] = useText()
  const [revealed, setRevealed] = useState("")

  const databases = useList(["server", server.id, "databases"], async () => {
    const { data } = await listServerDatabases({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const invalidate = [["server", server.id, "databases"]]
  const create = useAction(async () => {
    await createServerDatabase({
      path: { id: server.id },
      body: {
        name: name.trim() === "" ? null : name.trim(),
        remote,
        max_connections:
          maxConnections.trim() === "" ? null : Number(maxConnections),
        host: host.trim() === "" ? null : host.trim(),
      },
      throwOnError: true,
    })
  }, invalidate)
  const remove = useAction(
    (databaseId: string) =>
      deleteServerDatabase({
        path: { id: server.id, database_id: databaseId },
        throwOnError: true,
      }),
    invalidate,
  )
  const rotate = useAction(async (databaseId: string) => {
    const { data } = await rotateServerDatabasePassword({
      path: { id: server.id, database_id: databaseId },
      throwOnError: true,
    })
    setRevealed(data?.password ?? "")
  }, invalidate)

  const failure =
    databases.error ?? create.error ?? remove.error ?? rotate.error

  return (
    <Section title={t("servers.databases.title")} error={failure}>
      {access.can("database.create") ? (
        <FormRow
          submit={t("servers.databases.create")}
          pending={create.isPending}
          onSubmit={() => create.mutate(undefined)}
        >
          <Field
            id="database-name"
            label={t("servers.databases.nameOptional")}
            value={name}
            onChange={setName}
          />
          <Field
            id="database-remote"
            label={t("servers.databases.remoteAccess")}
            value={remote}
            onChange={setRemote}
            required
          />
          <Field
            id="database-max-connections"
            label={t("servers.databases.maxConnections")}
            type="number"
            value={maxConnections}
            onChange={setMaxConnections}
          />
          <Field
            id="database-host"
            label={t("servers.databases.hostIdOptional")}
            value={host}
            onChange={setHost}
          />
        </FormRow>
      ) : null}
      <DataTable
        rows={databases.data ?? []}
        rowKey={(row) => row.id}
        empty={t("servers.databases.empty")}
        columns={[
          { header: t("common.name"), render: (row) => row.name },
          {
            header: t("servers.databases.username"),
            render: (row) => row.username,
          },
          {
            header: t("servers.databases.remote"),
            render: (row) => row.remote,
          },
          { header: t("common.host"), render: (row) => row.host_id },
          {
            header: t("servers.databases.password"),
            render: (row) => row.password ?? t("common.hidden"),
          },
          {
            header: "",
            render: (row) => (
              <span className="flex flex-wrap gap-2">
                {access.can("database.update") ? (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={rotate.isPending}
                    onClick={() => rotate.mutate(row.id)}
                  >
                    {t("servers.databases.rotate")}
                  </Button>
                ) : null}
                {access.can("database.delete") ? (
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
      {revealed ? (
        <p role="status" className="text-sm break-all text-muted-foreground">
          {t("servers.databases.newPassword", { password: revealed })}
        </p>
      ) : null}
    </Section>
  )
}
