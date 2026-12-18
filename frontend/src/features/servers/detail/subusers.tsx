import { useState } from "react"
import type { ServerView } from "@/client"
import {
  addSubuser,
  listSubusers,
  removeSubuser,
  updateSubuser,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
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

const DEFAULT_PERMISSIONS = "control.start, control.stop, control.restart"

function parsePermissions(text: string): string[] {
  return text
    .split(",")
    .map((value) => value.trim())
    .filter((value) => value !== "")
}

/// Per-server subuser management.
export function SubusersTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const subusers = useList(["server", server.id, "subusers"], async () => {
    const { data } = await listSubusers({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const invalidate = [["server", server.id, "subusers"]]

  const [email, setEmail] = useText()
  const [permissions, setPermissions] = useText(DEFAULT_PERMISSIONS)
  const [editing, setEditing] = useState<Record<string, string>>({})

  const add = useAction(async () => {
    await addSubuser({
      path: { id: server.id },
      body: { email, permissions: parsePermissions(permissions) },
      throwOnError: true,
    })
  }, invalidate)
  const update = useAction(
    (input: { userId: string; permissions: string[] }) =>
      updateSubuser({
        path: { id: server.id, user_id: input.userId },
        body: { permissions: input.permissions },
        throwOnError: true,
      }),
    invalidate,
  )
  const remove = useAction(
    (userId: string) =>
      removeSubuser({
        path: { id: server.id, user_id: userId },
        throwOnError: true,
      }),
    invalidate,
  )

  return (
    <Section
      title="Subusers"
      description="Accounts granted access to this server."
      error={subusers.error ?? add.error ?? update.error ?? remove.error}
    >
      {access.can("user.create") ? (
        <FormRow
          submit="Add subuser"
          pending={add.isPending}
          onSubmit={() => add.mutate(undefined)}
        >
          <Field
            id="subuser-email"
            label="Email"
            type="email"
            value={email}
            onChange={setEmail}
            required
          />
          <Field
            id="subuser-permissions"
            label="Permissions (comma separated)"
            value={permissions}
            onChange={setPermissions}
            required
          />
        </FormRow>
      ) : null}
      <DataTable
        rows={subusers.data ?? []}
        rowKey={(row) => row.user_id}
        columns={[
          { header: "Email", render: (row) => row.email },
          {
            header: "Permissions",
            render: (row) =>
              access.can("user.update") ? (
                <span className="flex flex-wrap items-center gap-2">
                  <Input
                    aria-label={`Permissions for ${row.email}`}
                    value={editing[row.user_id] ?? row.permissions.join(", ")}
                    onChange={(event) =>
                      setEditing((previous) => ({
                        ...previous,
                        [row.user_id]: event.target.value,
                      }))
                    }
                  />
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={update.isPending}
                    onClick={() =>
                      update.mutate({
                        userId: row.user_id,
                        permissions: parsePermissions(
                          editing[row.user_id] ?? row.permissions.join(", "),
                        ),
                      })
                    }
                  >
                    Update
                  </Button>
                </span>
              ) : (
                row.permissions.join(", ")
              ),
          },
          {
            header: "",
            render: (row) =>
              access.can("user.delete") ? (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(row.user_id)}
                >
                  Remove
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}
