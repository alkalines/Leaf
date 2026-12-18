import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { getPanelSettings, updatePanelSettings } from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { SelectInput, SelectOption } from "@/features/admin/kit"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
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

/// Runtime panel settings grouped by area: display, mail, backup, captcha,
/// operations, and rate limits.
export function PanelRuntimeSettings() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "settings update") : false
  const { t } = useTranslation()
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
      toast.success(t("admin.runtime.saved"))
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
      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {locks?.read_only || locks?.demo_mode ? (
        <p className="text-sm text-muted-foreground">
          {t("admin.runtime.readOnly")}
        </p>
      ) : null}

      {draft ? (
        <>
          <SettingsGroup
            title={t("admin.runtime.displayClients")}
            description={t("admin.runtime.displayClientsDesc")}
          >
            <SettingsRow
              title={t("admin.runtime.displayUnits")}
              description={t("admin.runtime.displayUnitsDesc")}
              htmlFor="runtime-display-units"
            >
              <SelectInput
                id="runtime-display-units"
                value={draft.displayUnits}
                onChange={(value) => update({ displayUnits: value })}
                disabled={isLocked("display_units")}
                className="w-44"
              >
                <SelectOption value="binary">
                  {t("admin.runtime.binary")}
                </SelectOption>
                <SelectOption value="decimal">
                  {t("admin.runtime.decimal")}
                </SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title={t("admin.runtime.displayWidth")}
              description={t("admin.runtime.displayWidthDesc")}
              htmlFor="runtime-display-width"
            >
              <SelectInput
                id="runtime-display-width"
                value={draft.displayWidth}
                onChange={(value) => update({ displayWidth: value })}
                disabled={isLocked("display_width")}
                className="w-44"
              >
                <SelectOption value="normal">
                  {t("admin.runtime.normal")}
                </SelectOption>
                <SelectOption value="wide">
                  {t("admin.runtime.wide")}
                </SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title={t("admin.runtime.navigationLayout")}
              description={t("admin.runtime.navigationLayoutDesc")}
              htmlFor="runtime-navigation-layout"
            >
              <SelectInput
                id="runtime-navigation-layout"
                value={draft.navigationLayout}
                onChange={(value) => update({ navigationLayout: value })}
                disabled={isLocked("navigation_layout")}
                className="w-44"
              >
                <SelectOption value="side">
                  {t("admin.runtime.side")}
                </SelectOption>
                <SelectOption value="top">
                  {t("admin.runtime.top")}
                </SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title={t("admin.runtime.defaultLanguage")}
              description={t("admin.runtime.defaultLanguageDesc")}
              htmlFor="runtime-default-language"
            >
              <SelectInput
                id="runtime-default-language"
                value={draft.defaultLanguage}
                onChange={(value) => update({ defaultLanguage: value })}
                disabled={isLocked("default_language")}
                className="w-44"
              >
                <SelectOption value="en-US">
                  {t("admin.runtime.english")}
                </SelectOption>
                <SelectOption value="pt-BR">Português (Brasil)</SelectOption>
              </SelectInput>
            </SettingsRow>
            <SettingsRow
              title={t("admin.runtime.clientAllocations")}
              description={t("admin.runtime.clientAllocationsDesc")}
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
              title={t("admin.runtime.clientDatabases")}
              description={t("admin.runtime.clientDatabasesDesc")}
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
              title={t("admin.runtime.clientDatabasesAllowRandom")}
              description={t("admin.runtime.clientDatabasesAllowRandomDesc")}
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
              title={t("admin.runtime.allocationCreation")}
              description={t("admin.runtime.allocationCreationDesc")}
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
              title={t("admin.runtime.portRange")}
              description={t("admin.runtime.portRangeDesc")}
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
                <span className="text-sm text-muted-foreground">
                  {t("admin.runtime.to")}
                </span>
                <Input
                  aria-label={t("admin.runtime.lastPort")}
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
              title={t("admin.runtime.editableDescriptions")}
              description={t("admin.runtime.editableDescriptionsDesc")}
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
              title={t("admin.runtime.fileEditLimit")}
              description={t("admin.runtime.fileEditLimitDesc")}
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
              title={t("admin.runtime.transferTimeout")}
              description={t("admin.runtime.transferTimeoutDesc")}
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
            title={t("admin.runtime.mail")}
            description={t("admin.runtime.mailDesc")}
          >
            {(
              [
                [
                  "enabled",
                  t("admin.runtime.mail.master"),
                  "mail_notifications.enabled",
                ],
                [
                  "accountCreated",
                  t("admin.runtime.mail.accountCreated"),
                  "mail_notifications.account_created",
                ],
                [
                  "subuserAdded",
                  t("admin.runtime.mail.subuserAdded"),
                  "mail_notifications.subuser_added",
                ],
                [
                  "subuserRemoved",
                  t("admin.runtime.mail.subuserRemoved"),
                  "mail_notifications.subuser_removed",
                ],
                [
                  "installCompleted",
                  t("admin.runtime.mail.installCompleted"),
                  "mail_notifications.install_completed",
                ],
                [
                  "reinstallCompleted",
                  t("admin.runtime.mail.reinstallCompleted"),
                  "mail_notifications.reinstall_completed",
                ],
                [
                  "backupCompleted",
                  t("admin.runtime.mail.backupCompleted"),
                  "mail_notifications.backup_completed",
                ],
                [
                  "restoreCompleted",
                  t("admin.runtime.mail.restoreCompleted"),
                  "mail_notifications.restore_completed",
                ],
                [
                  "restoreFailed",
                  t("admin.runtime.mail.restoreFailed"),
                  "mail_notifications.restore_failed",
                ],
              ] as const
            ).map(([key, title, lockKey]) => (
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
            title={t("admin.runtime.backupThrottling")}
            description={t("admin.runtime.backupThrottlingDesc")}
          >
            <SettingsRow
              title={t("admin.runtime.throttleLimit")}
              description={t("admin.runtime.throttleLimitDesc")}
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
              title={t("admin.runtime.throttlePeriod")}
              description={t("admin.runtime.throttlePeriodDesc")}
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
            title={t("admin.runtime.avatarCaptcha")}
            description={t("admin.runtime.avatarCaptchaDesc")}
          >
            <SettingsRow
              title={t("admin.runtime.avatarProvider")}
              description={t("admin.runtime.avatarProviderDesc")}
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
              title={t("admin.runtime.captcha")}
              description={t("admin.runtime.captchaDesc")}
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
              title={t("admin.runtime.captchaProvider")}
              description={t("admin.runtime.captchaProviderDesc")}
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
            title={t("admin.runtime.operations")}
            description={t("admin.runtime.operationsDesc")}
          >
            <SettingsRow
              title={t("admin.runtime.activityRetention")}
              description={t("admin.runtime.activityRetentionDesc")}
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
              title={t("admin.runtime.hideAdmin")}
              description={t("admin.runtime.hideAdminDesc")}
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
              title={t("admin.runtime.webhookRetention")}
              description={t("admin.runtime.webhookRetentionDesc")}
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
              title={t("admin.runtime.webhookTimeout")}
              description={t("admin.runtime.webhookTimeoutDesc")}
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
              title={t("admin.runtime.dashboardUpdate")}
              description={t("admin.runtime.dashboardUpdateDesc")}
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
              title={t("admin.runtime.rateLimits")}
              description={t("admin.runtime.rateLimitsDesc")}
            >
              {Object.entries(draft.rateLimits).map(([action, value]) => (
                <SettingsRow
                  key={action}
                  title={action}
                  description={t("admin.runtime.rateLimitDesc")}
                  htmlFor={`runtime-rate-${action}`}
                >
                  <div className="flex items-center gap-2">
                    <Input
                      id={`runtime-rate-${action}`}
                      type="number"
                      aria-label={t("admin.runtime.limit", { action })}
                      className="w-24"
                      value={value.limit}
                      disabled={isLocked(`rate_limits.${action}.limit`)}
                      onChange={(event) =>
                        updateRateLimit(action, { limit: event.target.value })
                      }
                    />
                    <Input
                      type="number"
                      aria-label={t("admin.runtime.periodSeconds", {
                        action,
                      })}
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
              {save.isPending
                ? t("common.savingDots")
                : t("admin.runtime.save")}
            </Button>
          </div>
        </>
      ) : (
        <p className="text-sm text-muted-foreground">
          {t("admin.runtime.loading")}
        </p>
      )}
    </div>
  )
}
