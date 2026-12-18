import { useState } from "react"
import type { ServerPermissionGroupView, ServerView } from "@/client"
import {
  addSubuser,
  listServerPermissions,
  listSubusers,
  removeSubuser,
  updateSubuser,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Label } from "@/components/ui/label"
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

const DEFAULT_PERMISSIONS = ["control.start", "control.stop", "control.restart"]

function togglePermission(permissions: string[], permission: string): string[] {
  return permissions.includes(permission)
    ? permissions.filter((item) => item !== permission)
    : [...permissions, permission]
}

/// Grouped server permission checkboxes from the API catalog.
function PermissionPicker({
  idPrefix,
  groups,
  selected,
  onToggle,
  ariaLabel,
}: {
  idPrefix: string
  groups: ServerPermissionGroupView[]
  selected: string[]
  onToggle: (permission: string) => void
  ariaLabel?: string
}) {
  return (
    <fieldset
      aria-label={ariaLabel}
      className="max-h-56 overflow-y-auto rounded-lg border p-2"
    >
      {groups.map((group) => (
        <div key={group.area} className="mb-2">
          <p className="text-xs font-medium text-muted-foreground">
            {group.area}
          </p>
          <div className="flex flex-col gap-1">
            {group.permissions.map((permission) => {
              const id = `${idPrefix}-${permission}`

              return (
                <label
                  key={permission}
                  htmlFor={id}
                  className="flex items-center gap-2 text-sm"
                >
                  <Checkbox
                    id={id}
                    checked={selected.includes(permission)}
                    onCheckedChange={() => onToggle(permission)}
                  />
                  {permission}
                </label>
              )
            })}
          </div>
        </div>
      ))}
    </fieldset>
  )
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
  const catalog = useList(["server-permissions"], async () => {
    const { data } = await listServerPermissions({ throwOnError: true })

    return data?.groups ?? []
  })
  const invalidate = [["server", server.id, "subusers"]]

  const [email, setEmail] = useText()
  const [permissions, setPermissions] = useState<string[]>(DEFAULT_PERMISSIONS)
  const [editing, setEditing] = useState<Record<string, string[]>>({})

  const add = useAction(async () => {
    if (permissions.length === 0) {
      return
    }

    await addSubuser({
      path: { id: server.id },
      body: { email, permissions },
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
      error={
        subusers.error ??
        catalog.error ??
        add.error ??
        update.error ??
        remove.error
      }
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
          <div className="flex flex-col gap-1.5">
            <Label>{t("servers.subusers.permissionsLabel")}</Label>
            <PermissionPicker
              idPrefix="subuser-permissions"
              groups={catalog.data ?? []}
              selected={permissions}
              onToggle={(permission) =>
                setPermissions((current) =>
                  togglePermission(current, permission),
                )
              }
            />
          </div>
        </FormRow>
      ) : null}
      <DataTable
        rows={subusers.data ?? []}
        rowKey={(row) => row.user_id}
        columns={[
          { header: t("common.email"), render: (row) => row.email },
          {
            header: t("common.permissions"),
            render: (row) => {
              if (!access.can("user.update")) {
                return row.permissions.join(", ")
              }
              const selected = editing[row.user_id] ?? row.permissions

              return (
                <div className="flex flex-col gap-2">
                  <PermissionPicker
                    idPrefix={`subuser-permissions-${row.user_id}`}
                    groups={catalog.data ?? []}
                    selected={selected}
                    ariaLabel={t("servers.subusers.permissionsFor", {
                      email: row.email,
                    })}
                    onToggle={(permission) =>
                      setEditing((previous) => ({
                        ...previous,
                        [row.user_id]: togglePermission(
                          previous[row.user_id] ?? row.permissions,
                          permission,
                        ),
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
                        permissions: selected,
                      })
                    }
                  >
                    {t("servers.subusers.update")}
                  </Button>
                </div>
              )
            },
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
