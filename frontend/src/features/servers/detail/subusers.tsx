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
import { useTranslation } from "@/lib/i18n"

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
  const { t } = useTranslation()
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
      title={t("servers.subusers.title")}
      description={t("servers.subusers.description")}
      error={subusers.error ?? add.error ?? update.error ?? remove.error}
    >
      {access.can("user.create") ? (
        <FormRow
          submit={t("servers.subusers.add")}
          pending={add.isPending}
          onSubmit={() => add.mutate(undefined)}
        >
          <Field
            id="subuser-email"
            label={t("common.email")}
            type="email"
            value={email}
            onChange={setEmail}
            required
          />
          <Field
            id="subuser-permissions"
            label={t("servers.subusers.permissionsLabel")}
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
          { header: t("common.email"), render: (row) => row.email },
          {
            header: t("common.permissions"),
            render: (row) =>
              access.can("user.update") ? (
                <span className="flex flex-wrap items-center gap-2">
                  <Input
                    aria-label={t("servers.subusers.permissionsFor", {
                      email: row.email,
                    })}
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
                    {t("servers.subusers.update")}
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
                  {t("common.remove")}
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}
