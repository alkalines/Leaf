import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { Construction } from "lucide-react"
import { useState } from "react"
import {
  removeServer,
  type ServerView,
  setServerNotes,
  suspendServer,
  unsuspendServer,
  updateServer,
} from "@/client"

import { hasPermission } from "@/components/admin/permissions"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import {
  EmptyState,
  ErrorAlert,
  LoadingText,
} from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Textarea } from "@/components/ui/textarea"
import { Field } from "@/features/admin/kit"
import { useServerAccess } from "@/features/servers/access"
import { useSession } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"
import { useServer } from "./server"
import { SftpCredentialsCard } from "./sftp-card"
import { ServerWebhooksCard } from "./webhooks"

/// The server settings page: a Server details card, an SFTP Credentials card,
/// a to-be-constructed Notifications card for permitted administrators, and a
/// Danger zone card for suspend and delete. Cloning and migration are deferred
/// to the future `add-user-server-clone-migration` change.
export function SettingsPage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  return <ServerSettings server={server.data} />
}

/// The Notifications card is a to-be-constructed placeholder until the unified
/// notification system lands: the card header stays visible while the data
/// rows blur under the empty state.
function NotificationsPlaceholder({ serverId }: { serverId: string }) {
  return (
    <ServerWebhooksCard
      serverId={serverId}
      placeholder={
        <EmptyState
          icon={Construction}
          title="To be constructed"
          description="Server notifications and webhooks are being built."
        />
      }
    />
  )
}

function ServerSettings({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const session = useSession()
  const account = session.data
  const canWebhooks = account ? hasPermission(account, "log list") : false
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [name, setName] = useState(server.name)
  const [description, setDescription] = useState(server.notes)
  const [tags, setTags] = useState<string[]>(server.tags)
  const [confirmDelete, setConfirmDelete] = useState(false)

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: keys.server(server.id) })
    void queryClient.invalidateQueries({ queryKey: keys.servers })
  }

  const save = useMutation({
    mutationFn: async () => {
      await updateServer({
        path: { id: server.id },
        body: { name },
        throwOnError: true,
      })
      await setServerNotes({
        path: { id: server.id },
        body: {
          notes: description,
          tags,
        },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const suspend = useMutation({
    mutationFn: async () => {
      await suspendServer({ path: { id: server.id }, throwOnError: true })
    },
    onSuccess: invalidate,
  })

  const unsuspend = useMutation({
    mutationFn: async () => {
      await unsuspendServer({ path: { id: server.id }, throwOnError: true })
    },
    onSuccess: invalidate,
  })

  const remove = useMutation({
    mutationFn: async () => {
      await removeServer({ path: { id: server.id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.servers })
      void navigate({
        to: server.kind === "vm" ? "/servers/vms" : "/servers/containers",
      })
    },
  })

  const dangerError = suspend.error ?? unsuspend.error ?? remove.error

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle>
            <h2>Server details</h2>
          </CardTitle>
          <CardDescription>
            Name, description, and tags for this server.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              save.mutate()
            }}
          >
            <Field id="server-name" label="Name">
              <Input
                id="server-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                required
              />
            </Field>
            <Field id="server-description" label="Description">
              <Textarea
                id="server-description"
                value={description}
                onChange={(event) => setDescription(event.target.value)}
              />
            </Field>
            <MultiValueInput
              id="server-tags"
              label="Tags"
              value={tags}
              onChange={setTags}
              placeholder="Add tag…"
            />
            <ErrorAlert error={save.error} />
            <div className="flex justify-end">
              <Button type="submit" disabled={save.isPending}>
                {save.isPending ? "Saving" : "Save"}
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>

      {server.kind !== "vm" ? (
        <SftpCredentialsCard serverId={server.id} />
      ) : null}
      {canWebhooks ? <NotificationsPlaceholder serverId={server.id} /> : null}

      <Card>
        <CardHeader>
          <CardTitle>
            <h2>Danger zone</h2>
          </CardTitle>
          <CardDescription>
            Suspend or permanently delete this server.
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          <ErrorAlert error={dangerError} />
          {access.fullAccess ? (
            <div className="flex flex-wrap gap-2">
              {server.suspended ? (
                <Button
                  variant="outline"
                  disabled={unsuspend.isPending}
                  onClick={() => unsuspend.mutate()}
                >
                  Unsuspend
                </Button>
              ) : (
                <Button
                  variant="destructive"
                  disabled={suspend.isPending}
                  onClick={() => suspend.mutate()}
                >
                  Suspend
                </Button>
              )}
              <Button
                variant="destructive"
                disabled={remove.isPending}
                onClick={() => setConfirmDelete(true)}
              >
                Delete
              </Button>
            </div>
          ) : null}
        </CardContent>
      </Card>

      {access.fullAccess ? (
        <ConfirmDialog
          open={confirmDelete}
          onOpenChange={setConfirmDelete}
          title="Delete server"
          description={<>Delete {server.name}? This action cannot be undone.</>}
          confirmLabel="Delete"
          pending={remove.isPending}
          onConfirm={() => remove.mutate()}
        />
      ) : null}
    </div>
  )
}
