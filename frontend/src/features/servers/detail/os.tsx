import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import {
  listTemplates,
  rebuildServer,
  type ServerView,
  setServerRootPassword,
  type TemplateView,
} from "@/client"
import { PasswordInput } from "@/components/auth/password-input"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import {
  PageHeader,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Field, SelectInput, SelectOption, useList } from "@/features/admin/kit"
import { keys } from "@/lib/api"
import { useServerAccess } from "../access"

/// Operating system management for a virtual machine: the current OS, the
/// reinstall limit, a reinstall form, and the root password change.
export function OperatingSystemPanel({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const templates = useList([...keys.resource("templates"), "vm"], async () => {
    const { data } = await listTemplates({
      query: { kind: "vm" },
      throwOnError: true,
    })

    return (data?.data ?? []).filter((template) => template.enabled)
  })
  const [templateId, setTemplateId] = useState(server.template_id ?? "")
  const [reinstallPassword, setReinstallPassword] = useState("")
  const [confirmReinstall, setConfirmReinstall] = useState(false)
  const [rootPassword, setRootPassword] = useState("")
  const list: TemplateView[] = templates.data ?? []
  const selected = list.find((template) => template.id === templateId)
  const current = list.find((template) => template.id === server.template_id)
  const currentLabel = current
    ? `${current.distribution} ${current.version}`
    : server.image
  const running = server.status === "running"

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: keys.server(server.id) })
    void queryClient.invalidateQueries({ queryKey: keys.servers })
  }

  const reinstall = useMutation({
    mutationFn: async (template: string) => {
      await rebuildServer({
        path: { id: server.id },
        body: { template, root_password: reinstallPassword },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setConfirmReinstall(false)
      setReinstallPassword("")
      invalidate()
    },
  })

  const changePassword = useMutation({
    mutationFn: async () => {
      await setServerRootPassword({
        path: { id: server.id },
        body: { root_password: rootPassword },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setRootPassword("")
      invalidate()
    },
  })

  return (
    <div className="flex flex-col gap-6">
      <PageHeader
        title="Operating system"
        description="Reinstall the operating system or change the root password."
      />

      <SettingsGroup
        title="Current operating system"
        description="The template the server was created from."
      >
        <SettingsRow title="Operating system">
          <span className="text-sm font-medium">{currentLabel}</span>
        </SettingsRow>
        <SettingsRow title="Reinstalls">
          <span className="text-sm font-medium">
            {server.reinstall_count} /{" "}
            {server.reinstall_limit === 0
              ? "Unlimited"
              : server.reinstall_limit}
          </span>
        </SettingsRow>
      </SettingsGroup>

      <SettingsGroup
        title="Reinstall OS"
        description="Replaces the disk with a fresh install of the chosen OS."
        error={reinstall.error}
        surfaceClassName="flex flex-col gap-4 p-4"
      >
        <form
          className="flex flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault()
            setConfirmReinstall(true)
          }}
        >
          <Field id="os-template" label="Operating system">
            <SelectInput
              id="os-template"
              value={templateId}
              onChange={setTemplateId}
            >
              {list.map((template) => (
                <SelectOption key={template.id} value={template.id}>
                  {template.name}
                </SelectOption>
              ))}
            </SelectInput>
          </Field>
          {list.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              No VM templates are available.
            </p>
          ) : null}
          <Field id="reinstall-password" label="Root password">
            <PasswordInput
              id="reinstall-password"
              autoComplete="new-password"
              required
              value={reinstallPassword}
              onChange={(event) => setReinstallPassword(event.target.value)}
            />
          </Field>
          <div className="flex justify-end">
            <Button
              type="submit"
              variant="destructive"
              disabled={!selected || reinstall.isPending}
            >
              Reinstall OS
            </Button>
          </div>
        </form>
      </SettingsGroup>

      {access.fullAccess ? (
        <SettingsGroup
          title="Root password"
          description="Change the root password of the running server."
          error={changePassword.error}
          surfaceClassName="flex flex-col gap-4 p-4"
        >
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              changePassword.mutate()
            }}
          >
            <Field id="root-password" label="New root password">
              <PasswordInput
                id="root-password"
                autoComplete="new-password"
                required
                disabled={!running}
                value={rootPassword}
                onChange={(event) => setRootPassword(event.target.value)}
              />
            </Field>
            {!running ? (
              <p className="text-sm text-muted-foreground">
                Start the server to change the root password.
              </p>
            ) : null}
            <div className="flex justify-end">
              <Button
                type="submit"
                disabled={!running || changePassword.isPending}
              >
                Change root password
              </Button>
            </div>
          </form>
        </SettingsGroup>
      ) : null}

      <ConfirmDialog
        open={confirmReinstall}
        onOpenChange={setConfirmReinstall}
        title="Reinstall OS"
        description={
          <>
            Reinstall {server.name} with {selected?.name ?? "the selected OS"}?
            All data on the server will be erased.
          </>
        }
        confirmLabel="Reinstall"
        pending={reinstall.isPending}
        onConfirm={() => {
          if (selected) {
            reinstall.mutate(selected.name)
          }
        }}
      />
    </div>
  )
}
