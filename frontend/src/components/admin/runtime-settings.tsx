import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { getPanelSettings, updatePanelSettings } from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { SelectInput, SelectOption } from "@/features/admin/kit"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { ErrorAlert } from "./common"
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

type RateLimitDraft = {
  limit: string
  periodSeconds: string
}

type RuntimeDraft = {
  displayUnits: string
  displayWidth: string
  navigationLayout: string
  defaultLanguage: string
  clientAllocationsEnabled: boolean
  clientDatabasesEnabled: boolean
  clientDatabasesAllowRandom: boolean
  allocationCreationEnabled: boolean
  portRangeStart: string
  portRangeEnd: string
  editableServerDescriptions: boolean
  fileEditLimitBytes: string
  transferBatchTimeoutMinutes: string
  mail: MailDraft
  backupThrottleLimit: string
  backupThrottlePeriodMinutes: string
  avatarProvider: string
  captchaEnabled: boolean
  captchaProvider: string
  activityRetentionDays: string
  activityHideAdmin: boolean
  webhookRetentionDays: string
  webhookTimeoutSeconds: string
  dashboardUpdateEntry: boolean
  rateLimits: Record<string, RateLimitDraft>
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

/// Runtime panel settings grouped by area: display, mail, backup, captcha,
/// operations, and rate limits.
export function PanelRuntimeSettings() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "settings update") : false
  const [draft, setDraft] = useState<RuntimeDraft | null>(null)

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
    const data = settings.data
    const rateLimits: Record<string, RateLimitDraft> = {}
    for (const [action, value] of Object.entries(data.operations.rate_limits)) {
      rateLimits[action] = {
        limit: String(value.limit),
        periodSeconds: String(value.period_seconds),
      }
    }
    setDraft({
      displayUnits: data.general.display_units,
      displayWidth: data.general.display_width,
      navigationLayout: data.general.navigation_layout,
      defaultLanguage: data.general.default_language,
      clientAllocationsEnabled: data.general.client_allocations_enabled,
      clientDatabasesEnabled: data.general.client_databases_enabled,
      clientDatabasesAllowRandom: data.general.client_databases_allow_random,
      allocationCreationEnabled: data.general.allocation_creation_enabled,
      portRangeStart: String(data.general.allocation_port_range.start),
      portRangeEnd: String(data.general.allocation_port_range.end),
      editableServerDescriptions: data.general.editable_server_descriptions,
      fileEditLimitBytes: String(data.general.file_edit_limit_bytes),
      transferBatchTimeoutMinutes: String(
        data.general.transfer_batch_timeout_minutes,
      ),
      mail: {
        enabled: data.mail.enabled,
        accountCreated: data.mail.account_created,
        subuserAdded: data.mail.subuser_added,
        subuserRemoved: data.mail.subuser_removed,
        installCompleted: data.mail.install_completed,
        reinstallCompleted: data.mail.reinstall_completed,
        backupCompleted: data.mail.backup_completed,
        restoreCompleted: data.mail.restore_completed,
        restoreFailed: data.mail.restore_failed,
      },
      backupThrottleLimit: String(data.backup.backup_throttle_limit),
      backupThrottlePeriodMinutes: String(
        data.backup.backup_throttle_period_minutes,
      ),
      avatarProvider: data.miscellaneous.avatar_provider,
      captchaEnabled: data.miscellaneous.captcha_enabled,
      captchaProvider: data.miscellaneous.captcha_provider,
      activityRetentionDays: String(data.operations.activity_retention_days),
      activityHideAdmin: data.operations.activity_hide_admin,
      webhookRetentionDays: String(data.operations.webhook_retention_days),
      webhookTimeoutSeconds: String(data.operations.webhook_timeout_seconds),
      dashboardUpdateEntry: data.operations.dashboard_update_entry,
      rateLimits,
    })
  }, [settings.data, draft])

  const save = useMutation({
    mutationFn: async (input: RuntimeDraft) => {
      const { data } = await updatePanelSettings({
        body: {
          display_units: input.displayUnits,
          display_width: input.displayWidth,
          navigation_layout: input.navigationLayout,
          default_language: input.defaultLanguage,
          client_allocations_enabled: input.clientAllocationsEnabled,
          client_databases_enabled: input.clientDatabasesEnabled,
          client_databases_allow_random: input.clientDatabasesAllowRandom,
          allocation_creation_enabled: input.allocationCreationEnabled,
          allocation_port_range: {
            start: Number(input.portRangeStart),
            end: Number(input.portRangeEnd),
          },
          editable_server_descriptions: input.editableServerDescriptions,
          file_edit_limit_bytes: Number(input.fileEditLimitBytes),
          transfer_batch_timeout_minutes: Number(
            input.transferBatchTimeoutMinutes,
          ),
          mail_notifications: {
            enabled: input.mail.enabled,
            account_created: input.mail.accountCreated,
            subuser_added: input.mail.subuserAdded,
            subuser_removed: input.mail.subuserRemoved,
            install_completed: input.mail.installCompleted,
            reinstall_completed: input.mail.reinstallCompleted,
            backup_completed: input.mail.backupCompleted,
            restore_completed: input.mail.restoreCompleted,
            restore_failed: input.mail.restoreFailed,
          },
          backup_throttle_limit: Number(input.backupThrottleLimit),
          backup_throttle_period_minutes: Number(
            input.backupThrottlePeriodMinutes,
          ),
          captcha_enabled: input.captchaEnabled,
          captcha_provider: input.captchaProvider,
          activity_retention_days: Number(input.activityRetentionDays),
          activity_hide_admin: input.activityHideAdmin,
          webhook_retention_days: Number(input.webhookRetentionDays),
          webhook_timeout_seconds: Number(input.webhookTimeoutSeconds),
          dashboard_update_entry: input.dashboardUpdateEntry,
          rate_limits: Object.fromEntries(
            Object.entries(input.rateLimits).map(([action, value]) => [
              action,
              {
                limit: Number(value.limit),
                period_seconds: Number(value.periodSeconds),
              },
            ]),
          ),
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["admin", "settings"], data)
      setDraft(null)
      toast.success("Panel settings saved.")
    },
  })

  const locks = settings.data?.locks
  const environmentLocked =
    !canUpdate || Boolean(locks?.read_only) || Boolean(locks?.demo_mode)
  const isLocked = (key: string) =>
    environmentLocked || Boolean(locks?.locked_fields.includes(key))

  function update(patch: Partial<RuntimeDraft>) {
    setDraft((previous) => (previous ? { ...previous, ...patch } : previous))
  }

  function updateMail(patch: Partial<MailDraft>) {
    setDraft((previous) =>
      previous
        ? { ...previous, mail: { ...previous.mail, ...patch } }
        : previous,
    )
  }

  function updateRateLimit(action: string, patch: Partial<RateLimitDraft>) {
    setDraft((previous) =>
      previous
        ? {
            ...previous,
            rateLimits: {
              ...previous.rateLimits,
              [action]: { ...previous.rateLimits[action], ...patch },
            },
          }
        : previous,
    )
  }

  const failure = settings.error ?? save.error

  return (
    <div className="flex flex-col gap-6">
      <ErrorAlert error={failure} />

      {locks?.read_only || locks?.demo_mode ? (
        <p className="text-sm text-muted-foreground">
          Settings are read-only in this environment.
        </p>
      ) : null}

      {draft ? (
        <>
          <SettingsGroup
            title="Display and clients"
            description="Display units and width, navigation layout, client features, and limits."
          >
            <SettingsRow
              title="Display units"
              description="Binary or decimal storage prefixes."
              htmlFor="runtime-display-units"
            >
              <SelectInput
                id="runtime-display-units"
                value={draft.displayUnits}
                onChange={(value) => update({ displayUnits: value })}
                disabled={isLocked("display_units")}
                className="w-44"
              >
                <SelectOption value="binary">Binary</SelectOption>
                <SelectOption value="decimal">Decimal</SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title="Display width"
              description="Normal or wide content layout."
              htmlFor="runtime-display-width"
            >
              <SelectInput
                id="runtime-display-width"
                value={draft.displayWidth}
                onChange={(value) => update({ displayWidth: value })}
                disabled={isLocked("display_width")}
                className="w-44"
              >
                <SelectOption value="normal">Normal</SelectOption>
                <SelectOption value="wide">Wide</SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title="Navigation layout"
              description="Side or top primary navigation."
              htmlFor="runtime-navigation-layout"
            >
              <SelectInput
                id="runtime-navigation-layout"
                value={draft.navigationLayout}
                onChange={(value) => update({ navigationLayout: value })}
                disabled={isLocked("navigation_layout")}
                className="w-44"
              >
                <SelectOption value="side">Side</SelectOption>
                <SelectOption value="top">Top</SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title="Default language"
              description="Language anonymous visitors and accounts without a preference see."
              htmlFor="runtime-default-language"
            >
              <SelectInput
                id="runtime-default-language"
                value={draft.defaultLanguage}
                onChange={(value) => update({ defaultLanguage: value })}
                disabled={isLocked("default_language")}
                className="w-44"
              >
                <SelectOption value="en-US">English</SelectOption>
                <SelectOption value="pt-BR">Portuguese (Brazil)</SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title="Client allocations"
              description="Allow clients to add allocations."
              htmlFor="runtime-client-allocations"
            >
              <Switch
                id="runtime-client-allocations"
                checked={draft.clientAllocationsEnabled}
                disabled={isLocked("client_allocations_enabled")}
                onCheckedChange={(checked) =>
                  update({ clientAllocationsEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Client databases"
              description="Allow clients to manage databases."
              htmlFor="runtime-client-databases"
            >
              <Switch
                id="runtime-client-databases"
                checked={draft.clientDatabasesEnabled}
                disabled={isLocked("client_databases_enabled")}
                onCheckedChange={(checked) =>
                  update({ clientDatabasesEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Random database host"
              description="Allow clients to pick a random linked or global host and generate a missing name."
              htmlFor="runtime-client-databases-allow-random"
            >
              <Switch
                id="runtime-client-databases-allow-random"
                checked={draft.clientDatabasesAllowRandom}
                disabled={isLocked("client_databases_allow_random")}
                onCheckedChange={(checked) =>
                  update({ clientDatabasesAllowRandom: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Allocation creation"
              description="Allow clients to create allocations in the configured range."
              htmlFor="runtime-allocation-creation"
            >
              <Switch
                id="runtime-allocation-creation"
                checked={draft.allocationCreationEnabled}
                disabled={isLocked("allocation_creation_enabled")}
                onCheckedChange={(checked) =>
                  update({ allocationCreationEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Allocation port range"
              description="First and last port offered to clients."
              htmlFor="runtime-port-range-start"
            >
              <div className="flex items-center gap-2">
                <Input
                  id="runtime-port-range-start"
                  type="number"
                  className="w-24"
                  value={draft.portRangeStart}
                  disabled={isLocked("allocation_port_range")}
                  onChange={(event) =>
                    update({ portRangeStart: event.target.value })
                  }
                />
                <span className="text-sm text-muted-foreground">to</span>
                <Input
                  aria-label="Last port"
                  type="number"
                  className="w-24"
                  value={draft.portRangeEnd}
                  disabled={isLocked("allocation_port_range")}
                  onChange={(event) =>
                    update({ portRangeEnd: event.target.value })
                  }
                />
              </div>
            </SettingsRow>
            <SettingsRow
              title="Editable server descriptions"
              description="Allow owners to edit server descriptions."
              htmlFor="runtime-editable-descriptions"
            >
              <Switch
                id="runtime-editable-descriptions"
                checked={draft.editableServerDescriptions}
                disabled={isLocked("editable_server_descriptions")}
                onCheckedChange={(checked) =>
                  update({ editableServerDescriptions: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="File edit limit"
              description="Largest file readable in the file manager, in bytes."
              htmlFor="runtime-file-edit-limit"
            >
              <Input
                id="runtime-file-edit-limit"
                type="number"
                className="w-40"
                value={draft.fileEditLimitBytes}
                disabled={isLocked("file_edit_limit_bytes")}
                onChange={(event) =>
                  update({ fileEditLimitBytes: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Transfer batch timeout"
              description="Minutes a batch item may wait before failing."
              htmlFor="runtime-transfer-timeout"
            >
              <Input
                id="runtime-transfer-timeout"
                type="number"
                className="w-32"
                value={draft.transferBatchTimeoutMinutes}
                disabled={isLocked("transfer_batch_timeout_minutes")}
                onChange={(event) =>
                  update({ transferBatchTimeoutMinutes: event.target.value })
                }
              />
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup
            title="Mail notifications"
            description="Which events send notification mail."
          >
            {MAIL_TOGGLES.map(([key, title, lockKey]) => (
              <SettingsRow
                key={key}
                title={title}
                htmlFor={`runtime-mail-${key}`}
              >
                <Switch
                  id={`runtime-mail-${key}`}
                  checked={draft.mail[key]}
                  disabled={isLocked(lockKey)}
                  onCheckedChange={(checked) => updateMail({ [key]: checked })}
                />
              </SettingsRow>
            ))}
          </SettingsGroup>

          <SettingsGroup
            title="Backup throttling"
            description="Limit backup creations per period."
          >
            <SettingsRow
              title="Throttle limit"
              description="Backups allowed in the period; zero disables the throttle."
              htmlFor="runtime-backup-limit"
            >
              <Input
                id="runtime-backup-limit"
                type="number"
                className="w-32"
                value={draft.backupThrottleLimit}
                disabled={isLocked("backup_throttle_limit")}
                onChange={(event) =>
                  update({ backupThrottleLimit: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Throttle period"
              description="Throttle window in minutes."
              htmlFor="runtime-backup-period"
            >
              <Input
                id="runtime-backup-period"
                type="number"
                className="w-32"
                value={draft.backupThrottlePeriodMinutes}
                disabled={isLocked("backup_throttle_period_minutes")}
                onChange={(event) =>
                  update({ backupThrottlePeriodMinutes: event.target.value })
                }
              />
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup
            title="Avatar and captcha"
            description="Avatar source and captcha provider."
          >
            <SettingsRow
              title="Avatar provider"
              description="Where user avatars come from."
              htmlFor="runtime-avatar-provider"
            >
              <SelectInput
                id="runtime-avatar-provider"
                value={draft.avatarProvider}
                onChange={(value) => update({ avatarProvider: value })}
                disabled
                className="w-48"
              >
                {(settings.data?.miscellaneous.avatar_providers ?? []).map(
                  (provider) => (
                    <SelectOption key={provider} value={provider}>
                      {provider}
                    </SelectOption>
                  ),
                )}
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title="Captcha"
              description="Require captcha on sign-in and registration."
              htmlFor="runtime-captcha-enabled"
            >
              <Switch
                id="runtime-captcha-enabled"
                checked={draft.captchaEnabled}
                disabled={isLocked("captcha_enabled")}
                onCheckedChange={(checked) =>
                  update({ captchaEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Captcha provider"
              description="Provider used when captcha is enabled."
              htmlFor="runtime-captcha-provider"
            >
              <SelectInput
                id="runtime-captcha-provider"
                value={draft.captchaProvider}
                onChange={(value) => update({ captchaProvider: value })}
                disabled={isLocked("captcha_provider")}
                className="w-48"
              >
                {(settings.data?.miscellaneous.captcha_providers ?? []).map(
                  (provider) => (
                    <SelectOption key={provider} value={provider}>
                      {provider}
                    </SelectOption>
                  ),
                )}
              </SelectInput>
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup
            title="Operations"
            description="Activity retention, webhook delivery, and the dashboard update entry."
          >
            <SettingsRow
              title="Activity retention"
              description="Days activity records are kept."
              htmlFor="runtime-activity-retention"
            >
              <Input
                id="runtime-activity-retention"
                type="number"
                className="w-32"
                value={draft.activityRetentionDays}
                disabled={isLocked("activity_retention_days")}
                onChange={(event) =>
                  update({ activityRetentionDays: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Hide administrator activity"
              description="Hide administrator actions from server feeds."
              htmlFor="runtime-hide-admin"
            >
              <Switch
                id="runtime-hide-admin"
                checked={draft.activityHideAdmin}
                disabled={isLocked("activity_hide_admin")}
                onCheckedChange={(checked) =>
                  update({ activityHideAdmin: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Webhook retention"
              description="Days webhook delivery records are kept."
              htmlFor="runtime-webhook-retention"
            >
              <Input
                id="runtime-webhook-retention"
                type="number"
                className="w-32"
                value={draft.webhookRetentionDays}
                disabled={isLocked("webhook_retention_days")}
                onChange={(event) =>
                  update({ webhookRetentionDays: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Webhook timeout"
              description="Seconds a delivery may take."
              htmlFor="runtime-webhook-timeout"
            >
              <Input
                id="runtime-webhook-timeout"
                type="number"
                className="w-32"
                value={draft.webhookTimeoutSeconds}
                disabled={isLocked("webhook_timeout_seconds")}
                onChange={(event) =>
                  update({ webhookTimeoutSeconds: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Dashboard update entry"
              description="Show panel update controls on the admin dashboard."
              htmlFor="runtime-dashboard-update"
            >
              <Switch
                id="runtime-dashboard-update"
                checked={draft.dashboardUpdateEntry}
                disabled={isLocked("dashboard_update_entry")}
                onCheckedChange={(checked) =>
                  update({ dashboardUpdateEntry: checked })
                }
              />
            </SettingsRow>
          </SettingsGroup>

          {Object.keys(draft.rateLimits).length > 0 ? (
            <SettingsGroup
              title="Rate limits"
              description="Requests allowed per action and rolling window."
            >
              {Object.entries(draft.rateLimits).map(([action, value]) => (
                <SettingsRow
                  key={action}
                  title={action}
                  description="Limit and period in seconds."
                  htmlFor={`runtime-rate-${action}`}
                >
                  <div className="flex items-center gap-2">
                    <Input
                      id={`runtime-rate-${action}`}
                      type="number"
                      aria-label={`${action} limit`}
                      className="w-24"
                      value={value.limit}
                      disabled={isLocked(`rate_limits.${action}.limit`)}
                      onChange={(event) =>
                        updateRateLimit(action, { limit: event.target.value })
                      }
                    />
                    <Input
                      type="number"
                      aria-label={`${action} period seconds`}
                      className="w-24"
                      value={value.periodSeconds}
                      disabled={isLocked(
                        `rate_limits.${action}.period_seconds`,
                      )}
                      onChange={(event) =>
                        updateRateLimit(action, {
                          periodSeconds: event.target.value,
                        })
                      }
                    />
                  </div>
                </SettingsRow>
              ))}
            </SettingsGroup>
          ) : null}

          <div className="flex justify-end">
            <Button
              type="button"
              disabled={environmentLocked || save.isPending}
              onClick={() => save.mutate(draft)}
            >
              {save.isPending ? "Saving..." : "Save panel settings"}
            </Button>
          </div>
        </>
      ) : (
        <p className="text-sm text-muted-foreground">Loading settings</p>
      )}
    </div>
  )
}
