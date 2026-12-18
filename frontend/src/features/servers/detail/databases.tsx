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

/// Databases provisioned for one server on its database hosts.
export function DatabasesTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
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

    return data ?? []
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
    <Section title="Databases" error={failure}>
      {access.can("database.create") ? (
        <FormRow
          submit="Create database"
          pending={create.isPending}
          onSubmit={() => create.mutate(undefined)}
        >
          <Field
            id="database-name"
            label="Name (optional)"
            value={name}
            onChange={setName}
          />
          <Field
            id="database-remote"
            label="Remote access"
            value={remote}
            onChange={setRemote}
            required
          />
          <Field
            id="database-max-connections"
            label="Max connections (optional)"
            type="number"
            value={maxConnections}
            onChange={setMaxConnections}
          />
          <Field
            id="database-host"
            label="Host id (optional)"
            value={host}
            onChange={setHost}
          />
        </FormRow>
      ) : null}
      <DataTable
        rows={databases.data ?? []}
        rowKey={(row) => row.id}
        empty="No databases yet."
        columns={[
          { header: "Name", render: (row) => row.name },
          { header: "Username", render: (row) => row.username },
          { header: "Remote", render: (row) => row.remote },
          { header: "Host", render: (row) => row.host_id },
          {
            header: "Password",
            render: (row) => row.password ?? "hidden",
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
                    Rotate password
                  </Button>
                ) : null}
                {access.can("database.delete") ? (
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
      {revealed ? (
        <p role="status" className="text-sm break-all text-muted-foreground">
          New password: {revealed}
        </p>
      ) : null}
    </Section>
  )
}
