import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Construction } from "lucide-react"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import {
  getLoginThrottle,
  getPanelOperations,
  getPanelSettings,
  type PanelSettingsResponse,
  saveLoginThrottle,
  setMaintenance,
  type ThrottleView,
  updatePanelSettings,
  type UpdatePanelSettings,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import {
  EmptyState,
  ErrorAlert,
  LoadingText,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { SelectInput, SelectOption, useQueryData } from "@/features/admin/kit"
import { panelSettingsKey } from "@/features/admin/panel-settings"
import { useSession } from "@/features/sessions/hooks"

import { hasAnyPermission, hasPermission } from "./permissions"

type RateLimitDraft = {
  limit: string
  periodSeconds: string
}

type LimitsDraft = {
  rateLimits: Record<string, RateLimitDraft>
  captchaEnabled: boolean
  captchaProvider: string
  backupThrottleLimit: string
  backupThrottlePeriod: string
  maxLoginAttempts: string
  banSeconds: string
  transferBatchTimeoutMinutes: string
  activityRetentionDays: string
  activityHideAdmin: boolean
}

const RATE_LIMIT_LABELS: Record<string, string> = {
  websocket: "Websocket",
  "allocation-create": "Allocation create",
  "backup-restore": "Backup restore",
  "database-create": "Database create",
  "schedule-create": "Schedule create",
  "subuser-create": "Subuser create",
  "file-pull": "File pull",
}

const loginThrottleKey = ["admin", "login-throttle"] as const
const panelOperationsKey = ["panel", "operations"] as const

function limitsDraft(
  settings: PanelSettingsResponse,
  throttle: ThrottleView,
): LimitsDraft {
  const rateLimits: Record<string, RateLimitDraft> = {}
  for (const [action, value] of Object.entries(
    settings.operations.rate_limits,
  )) {
    rateLimits[action] = {
      limit: String(value.limit),
      periodSeconds: String(value.period_seconds),
    }
  }

  return {
    rateLimits,
    captchaEnabled: settings.miscellaneous.captcha_enabled,
    captchaProvider: settings.miscellaneous.captcha_provider,
    backupThrottleLimit: String(settings.backup.backup_throttle_limit),
    backupThrottlePeriod: String(
      settings.backup.backup_throttle_period_minutes,
    ),
    maxLoginAttempts: String(throttle.max_attempts),
    banSeconds: String(throttle.ban_seconds),
    transferBatchTimeoutMinutes: String(
      settings.general.transfer_batch_timeout_minutes,
    ),
    activityRetentionDays: String(settings.operations.activity_retention_days),
    activityHideAdmin: settings.operations.activity_hide_admin,
  }
}

function limitsBody(input: LimitsDraft): UpdatePanelSettings {
  return {
    rate_limits: Object.fromEntries(
      Object.entries(input.rateLimits).map(([action, value]) => [
        action,
        {
          limit: Number(value.limit),
          period_seconds: Number(value.periodSeconds),
        },
      ]),
    ),
    captcha_enabled: input.captchaEnabled,
    captcha_provider: input.captchaProvider,
    backup_throttle_limit: Number(input.backupThrottleLimit),
    backup_throttle_period_minutes: Number(input.backupThrottlePeriod),
    transfer_batch_timeout_minutes: Number(input.transferBatchTimeoutMinutes),
    activity_retention_days: Number(input.activityRetentionDays),
    activity_hide_admin: input.activityHideAdmin,
  }
}

/// Limits and security: container limits, login security, activity,
/// maintenance, and the inert notifications placeholder.
export function AdminLimitsSecurityScreen() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canSettings = account
    ? hasAnyPermission(account, ["settings view", "settings list"])
    : false
  const canPanel = account
    ? hasAnyPermission(account, ["panel view", "panel update"])
    : false
  const canUpdateSettings = account
    ? hasPermission(account, "settings update")
    : false
  const canUpdatePanel = account
    ? hasPermission(account, "panel update")
    : false
  const [draft, setDraft] = useState<LimitsDraft | null>(null)

  const settings = useQueryData(
    panelSettingsKey,
    async () => {
      const { data } = await getPanelSettings({ throwOnError: true })
      return data
    },
    { enabled: canSettings },
  )
  const throttle = useQueryData(
    loginThrottleKey,
    async () => {
      const { data } = await getLoginThrottle({ throwOnError: true })
      return data
    },
    { enabled: canSettings },
  )
  const operations = useQueryData(
    panelOperationsKey,
    async () => {
      const { data } = await getPanelOperations({ throwOnError: true })
      return data
    },
    { enabled: canPanel },
  )

  useEffect(() => {
    if (settings.data && throttle.data && draft === null) {
      setDraft(limitsDraft(settings.data, throttle.data))
    }
  }, [settings.data, throttle.data, draft])

  const save = useMutation({
    mutationFn: async (input: LimitsDraft) => {
      const [savedSettings, savedThrottle] = await Promise.all([
        updatePanelSettings({
          body: limitsBody(input),
          throwOnError: true,
        }),
        saveLoginThrottle({
          body: {
            max_attempts: Number(input.maxLoginAttempts),
            ban_seconds: Number(input.banSeconds),
          },
          throwOnError: true,
        }),
      ])

      return { settings: savedSettings.data, throttle: savedThrottle.data }
    },
    onSuccess: ({ settings: savedSettings, throttle: savedThrottle }) => {
      queryClient.setQueryData(panelSettingsKey, savedSettings)
      queryClient.setQueryData(loginThrottleKey, savedThrottle)
      setDraft(null)
      toast.success("Limits saved.")
    },
  })

  const toggleMaintenance = useMutation({
    mutationFn: async (enabled: boolean) => {
      const { data } = await setMaintenance({
        body: { enabled },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(panelOperationsKey, data)
      toast.success(
        data.maintenance
          ? "Maintenance mode enabled."
          : "Maintenance mode disabled.",
      )
    },
  })

  const locks = settings.data?.locks
  const environmentLocked =
    !canUpdateSettings || Boolean(locks?.read_only) || Boolean(locks?.demo_mode)
  const isLocked = (key: string) =>
    environmentLocked || Boolean(locks?.locked_fields.includes(key))

  function update(patch: Partial<LimitsDraft>) {
    setDraft((previous) => (previous ? { ...previous, ...patch } : previous))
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

  const failure =
    settings.error ??
    throttle.error ??
    operations.error ??
    save.error ??
    toggleMaintenance.error

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Limits & Security"
        description="Container limits, login security, activity, maintenance, and notifications."
      />
      <ErrorAlert error={failure} />

      {canSettings ? (
        draft ? (
          <form
            className="flex flex-col gap-8"
            onSubmit={(event) => {
              event.preventDefault()
              save.mutate(draft)
            }}
          >
            <SettingsGroup
              title="Container limits"
              description="Rate limits, backup throttling, and the transfer batch timeout."
            >
              {Object.entries(draft.rateLimits).map(([action, value]) => {
                const label = RATE_LIMIT_LABELS[action] ?? action

                return (
                  <SettingsRow
                    key={action}
                    title={label}
                    description="Requests allowed per period."
                    htmlFor={`limits-rate-${action}-limit`}
                  >
                    <div className="flex items-center gap-2">
                      <Input
                        id={`limits-rate-${action}-limit`}
                        type="number"
                        aria-label={`${label} limit`}
                        className="w-24"
                        value={value.limit}
                        disabled={isLocked(`rate_limits.${action}.limit`)}
                        onChange={(event) =>
                          updateRateLimit(action, { limit: event.target.value })
                        }
                      />
                      <Input
                        type="number"
                        aria-label={`${label} period seconds`}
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
                )
              })}
              <SettingsRow
                title="Backup throttle limit"
                description="Backups allowed per period; zero disables the throttle."
                htmlFor="limits-backup-limit"
              >
                <Input
                  id="limits-backup-limit"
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
                title="Backup throttle period"
                description="Throttle window in minutes."
                htmlFor="limits-backup-period"
              >
                <Input
                  id="limits-backup-period"
                  type="number"
                  className="w-32"
                  value={draft.backupThrottlePeriod}
                  disabled={isLocked("backup_throttle_period_minutes")}
                  onChange={(event) =>
                    update({ backupThrottlePeriod: event.target.value })
                  }
                />
              </SettingsRow>
              <SettingsRow
                title="Transfer batch timeout"
                description="Minutes a batch item may wait before failing."
                htmlFor="limits-transfer-timeout"
              >
                <Input
                  id="limits-transfer-timeout"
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
              title="Login security"
              description="Captcha and sign-in throttling."
            >
              <SettingsRow
                title="Captcha"
                description="Require captcha on sign-in and registration."
                htmlFor="limits-captcha-enabled"
              >
                <Switch
                  id="limits-captcha-enabled"
                  aria-label="Captcha enabled"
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
                htmlFor="limits-captcha-provider"
              >
                <SelectInput
                  id="limits-captcha-provider"
                  value={draft.captchaProvider}
                  onChange={(value) => update({ captchaProvider: value })}
                  disabled={isLocked("captcha_provider")}
                  className="w-48"
                >
                  {(
                    settings.data?.miscellaneous.captcha_providers ?? ["none"]
                  ).map((provider) => (
                    <SelectOption key={provider} value={provider}>
                      {provider}
                    </SelectOption>
                  ))}
                </SelectInput>
              </SettingsRow>
              <SettingsRow
                title="Max login attempts"
                description="Failed sign-in attempts before the account is temporarily blocked."
                htmlFor="limits-login-attempts"
              >
                <Input
                  id="limits-login-attempts"
                  type="number"
                  className="w-32"
                  value={draft.maxLoginAttempts}
                  disabled={environmentLocked}
                  onChange={(event) =>
                    update({ maxLoginAttempts: event.target.value })
                  }
                />
              </SettingsRow>
              <SettingsRow
                title="Login ban seconds"
                description="How long a blocked account waits before trying again."
                htmlFor="limits-login-ban"
              >
                <Input
                  id="limits-login-ban"
                  type="number"
                  className="w-32"
                  value={draft.banSeconds}
                  disabled={environmentLocked}
                  onChange={(event) =>
                    update({ banSeconds: event.target.value })
                  }
                />
              </SettingsRow>
            </SettingsGroup>

            <SettingsGroup
              title="Activity"
              description="Activity retention and administrator activity visibility."
            >
              <SettingsRow
                title="Activity retention"
                description="Days activity records are kept."
                htmlFor="limits-activity-retention"
              >
                <Input
                  id="limits-activity-retention"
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
                htmlFor="limits-hide-admin"
              >
                <Switch
                  id="limits-hide-admin"
                  aria-label="Hide administrator activity"
                  checked={draft.activityHideAdmin}
                  disabled={isLocked("activity_hide_admin")}
                  onCheckedChange={(checked) =>
                    update({ activityHideAdmin: checked })
                  }
                />
              </SettingsRow>
            </SettingsGroup>

            <div className="flex justify-end">
              <Button
                type="submit"
                disabled={environmentLocked || save.isPending}
              >
                {save.isPending ? "Saving..." : "Save limits"}
              </Button>
            </div>
          </form>
        ) : (
          <LoadingText>Loading settings</LoadingText>
        )
      ) : null}

      {canPanel ? (
        <SettingsGroup
          title="Maintenance"
          description="Block non-administrator writes while maintenance mode is on."
        >
          <SettingsRow
            title="Maintenance mode"
            description="Administrators keep access through the panel."
            htmlFor="limits-maintenance"
          >
            <Switch
              id="limits-maintenance"
              aria-label="Maintenance mode"
              checked={operations.data?.maintenance ?? false}
              disabled={
                !canUpdatePanel ||
                operations.isPending ||
                toggleMaintenance.isPending
              }
              onCheckedChange={(checked) => toggleMaintenance.mutate(checked)}
            />
          </SettingsRow>
        </SettingsGroup>
      ) : null}

      <SettingsGroup
        title="Notifications"
        description="Webhook delivery timeout and retention."
        surfaceClassName="p-4"
      >
        <EmptyState
          icon={Construction}
          title="To be constructed"
          description="Webhook timeout and retention settings are being built with the unified notification system."
          className="w-full border-0"
        />
      </SettingsGroup>
    </div>
  )
}
