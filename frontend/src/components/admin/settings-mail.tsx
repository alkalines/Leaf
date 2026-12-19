import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Construction } from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import { toast } from "sonner"
import { getPanelSettings, updatePanelSettings } from "@/client"
import { AdminPageHeader, ErrorAlert } from "@/components/admin/common"
import { EmailTemplatesSettings } from "@/components/admin/platform/email"
import {
  EmptyState,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import type { Page } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { hasPermission } from "./permissions"

type MailDraft = {
  enabled: boolean
  accountCreated: boolean
  subuserAdded: boolean
  subuserRemoved: boolean
  installCompleted: boolean
  reinstallCompleted: boolean
  backupCompleted: boolean
  restoreCompleted: boolean
  restoreFailed: boolean
}

const MAIL_TOGGLES = [
  ["enabled", "Master toggle", "mail_notifications.enabled"],
  ["accountCreated", "Account created", "mail_notifications.account_created"],
  ["subuserAdded", "Subuser added", "mail_notifications.subuser_added"],
  ["subuserRemoved", "Subuser removed", "mail_notifications.subuser_removed"],
  [
    "installCompleted",
    "Install completed",
    "mail_notifications.install_completed",
  ],
  [
    "reinstallCompleted",
    "Reinstall completed",
    "mail_notifications.reinstall_completed",
  ],
  [
    "backupCompleted",
    "Backup completed",
    "mail_notifications.backup_completed",
  ],
  [
    "restoreCompleted",
    "Restore completed",
    "mail_notifications.restore_completed",
  ],
  ["restoreFailed", "Restore failed", "mail_notifications.restore_failed"],
] as const

type SmtpRow = {
  id: string
  from: string
  host: string
  port: string
  transport: string
}

const emptySmtpPage = async (): Promise<Page<SmtpRow>> => ({
  data: [],
  meta: { page: 1, per_page: 25, total: 0 },
})

/// The admin Mail page: SMTP configuration stays a to-be-constructed
/// placeholder while mail notification toggles and email templates are
/// configurable below it.
export function AdminMailScreen() {
  const session = useSession()
  const account = session.data
  const canNotifications = account
    ? hasPermission(account, "settings view") ||
      hasPermission(account, "settings list")
    : false
  const canTemplates = account
    ? hasPermission(account, "email list") ||
      hasPermission(account, "email view")
    : false

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Mail"
        description="Outgoing mail transport, notification toggles, and templates."
      />
      <SmtpPlaceholder />
      {canNotifications ? <MailNotificationSettings /> : null}
      {canTemplates ? <EmailTemplatesSettings /> : null}
    </div>
  )
}

function SmtpPlaceholder() {
  const columns = useMemo<ColumnDef<DataGridFeatures, SmtpRow>[]>(
    () => [
      {
        id: "from",
        header: ({ column }) => (
          <DataGridColumnHeader title="From" column={column} visibility />
        ),
        cell: ({ row }) => row.original.from,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "host",
        header: ({ column }) => (
          <DataGridColumnHeader title="Host" column={column} visibility />
        ),
        cell: ({ row }) => row.original.host,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "port",
        header: ({ column }) => (
          <DataGridColumnHeader title="Port" column={column} visibility />
        ),
        cell: ({ row }) => row.original.port,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "transport",
        header: ({ column }) => (
          <DataGridColumnHeader title="Transport" column={column} visibility />
        ),
        cell: ({ row }) => row.original.transport,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <ResourceTable
      title="SMTP configuration"
      description="Outgoing mail transport for the panel."
      placeholder={
        <EmptyState
          icon={Construction}
          title="To be constructed"
          description="SMTP and SMTPS configuration is being built."
        />
      }
      columns={columns}
      getRowId={(row) => row.id}
      queryKey={["mail", "smtp"]}
      query={emptySmtpPage}
    />
  )
}

/// Mail notification toggles saved through the panel settings API.
export function MailNotificationSettings() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "settings update") : false
  const [draft, setDraft] = useState<MailDraft | null>(null)

  const settings = useQuery({
    queryKey: ["admin", "settings"],
    queryFn: async () => {
      try {
        const { data } = await getPanelSettings({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    if (!settings.data || draft !== null) {
      return
    }
    const mail = settings.data.mail
    setDraft({
      enabled: mail.enabled,
      accountCreated: mail.account_created,
      subuserAdded: mail.subuser_added,
      subuserRemoved: mail.subuser_removed,
      installCompleted: mail.install_completed,
      reinstallCompleted: mail.reinstall_completed,
      backupCompleted: mail.backup_completed,
      restoreCompleted: mail.restore_completed,
      restoreFailed: mail.restore_failed,
    })
  }, [settings.data, draft])

  const save = useMutation({
    mutationFn: async (input: MailDraft) => {
      const { data } = await updatePanelSettings({
        body: {
          mail_notifications: {
            enabled: input.enabled,
            account_created: input.accountCreated,
            subuser_added: input.subuserAdded,
            subuser_removed: input.subuserRemoved,
            install_completed: input.installCompleted,
            reinstall_completed: input.reinstallCompleted,
            backup_completed: input.backupCompleted,
            restore_completed: input.restoreCompleted,
            restore_failed: input.restoreFailed,
          },
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["admin", "settings"], data)
      setDraft(null)
      toast.success("Mail notifications saved.")
    },
  })

  const locks = settings.data?.locks
  const environmentLocked =
    !canUpdate || Boolean(locks?.read_only) || Boolean(locks?.demo_mode)
  const isLocked = (key: string) =>
    environmentLocked || Boolean(locks?.locked_fields.includes(key))
  const failure = settings.error ?? save.error

  function updateMail(patch: Partial<MailDraft>) {
    setDraft((previous) => (previous ? { ...previous, ...patch } : previous))
  }

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />
      {locks?.read_only || locks?.demo_mode ? (
        <p className="text-sm text-muted-foreground">
          Settings are read-only in this environment.
        </p>
      ) : null}
      {draft ? (
        <>
          <SettingsGroup
            title="Mail notifications"
            description="Which events send notification mail."
          >
            {MAIL_TOGGLES.map(([key, title, lockKey]) => (
              <SettingsRow
                key={key}
                title={title}
                htmlFor={`mail-notification-${key}`}
              >
                <Switch
                  id={`mail-notification-${key}`}
                  aria-label={title}
                  checked={draft[key]}
                  disabled={isLocked(lockKey)}
                  onCheckedChange={(checked) => updateMail({ [key]: checked })}
                />
              </SettingsRow>
            ))}
          </SettingsGroup>
          <div className="flex justify-end">
            <Button
              type="button"
              disabled={environmentLocked || save.isPending}
              onClick={() => save.mutate(draft)}
            >
              {save.isPending ? "Saving…" : "Save mail notifications"}
            </Button>
          </div>
        </>
      ) : (
        <p className="text-sm text-muted-foreground">Loading mail settings</p>
      )}
    </div>
  )
}
