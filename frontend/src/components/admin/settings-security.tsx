import { useEffect, useState } from "react"
import {
  getLdapSettings,
  getLoginThrottle,
  getSupportAccess,
  grantSupportAccess,
  revokeSupportAccess,
  saveLdapSettings,
  saveLoginThrottle,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Switch } from "@/components/ui/switch"
import {
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { useTranslation } from "@/lib/i18n"

/// LDAP authentication settings.
export function LdapSettingsTab() {
  const { t } = useTranslation()
  const ldap = useList(["admin-settings", "ldap"], async () => {
    const { data } = await getLdapSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const invalidate = [["admin-settings", "ldap"]]
  const [enabled, setEnabled] = useState(false)
  const [server, setServer] = useText()
  const [port, setPort] = useText("389")
  const [bindDn, setBindDn] = useText()
  const [bindPassword, setBindPassword] = useText()
  const [searchBase, setSearchBase] = useText()
  const [useTls, setUseTls] = useState(false)

  const settings = ldap.data?.[0]
  useEffect(() => {
    if (!settings) {
      return
    }

    setEnabled(settings.enabled)
    setServer(settings.server)
    setPort(String(settings.port))
    setBindDn(settings.bind_dn)
    setSearchBase(settings.user_search_base)
    setUseTls(settings.use_tls)
  }, [settings, setServer, setPort, setBindDn, setSearchBase])

  const saveLdap = useAction(async () => {
    await saveLdapSettings({
      body: {
        enabled,
        server,
        port: Number(port),
        bind_dn: bindDn,
        bind_password: bindPassword === "" ? null : bindPassword,
        user_search_base: searchBase,
        use_tls: useTls,
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <Section
      title={t("admin.security.ldap")}
      error={ldap.error ?? saveLdap.error}
    >
      {settings ? (
        <p className="text-sm text-muted-foreground">
          {t("admin.security.ldapStatus", {
            state: settings.enabled
              ? t("common.enabled")
              : t("common.disabled"),
            server: settings.server,
            port: settings.port,
          })}
        </p>
      ) : null}
      <FormRow
        submit={t("admin.security.saveLdap")}
        pending={saveLdap.isPending}
        onSubmit={() => saveLdap.mutate(undefined)}
      >
        <label
          htmlFor="ldap-enabled"
          className="flex items-center gap-2 text-sm"
        >
          <Switch
            id="ldap-enabled"
            checked={enabled}
            onCheckedChange={setEnabled}
          />
          {t("common.enabled")}
        </label>
        <Field
          id="ldap-server"
          label={t("admin.security.server")}
          value={server}
          onChange={setServer}
        />
        <Field
          id="ldap-port"
          label={t("common.port")}
          type="number"
          value={port}
          onChange={setPort}
          required
        />
        <Field
          id="ldap-bind-dn"
          label={t("admin.security.bindDn")}
          value={bindDn}
          onChange={setBindDn}
        />
        <Field
          id="ldap-bind-password"
          label={t("admin.security.bindPassword")}
          type="password"
          value={bindPassword}
          onChange={setBindPassword}
        />
        <Field
          id="ldap-search-base"
          label={t("admin.security.searchBase")}
          value={searchBase}
          onChange={setSearchBase}
        />
        <label htmlFor="ldap-tls" className="flex items-center gap-2 text-sm">
          <Switch id="ldap-tls" checked={useTls} onCheckedChange={setUseTls} />
          {t("admin.security.useTls")}
        </label>
      </FormRow>
    </Section>
  )
}

/// Login throttling policy.
export function LoginThrottleSettingsTab() {
  const { t } = useTranslation()
  const throttle = useList(["admin-settings", "throttle"], async () => {
    const { data } = await getLoginThrottle({ throwOnError: true })

    return data ? [data] : []
  })
  const invalidate = [["admin-settings", "throttle"]]
  const [maxAttempts, setMaxAttempts] = useText("5")
  const [banSeconds, setBanSeconds] = useText("900")

  const current = throttle.data?.[0]
  useEffect(() => {
    if (!current) {
      return
    }

    setMaxAttempts(String(current.max_attempts))
    setBanSeconds(String(current.ban_seconds))
  }, [current, setMaxAttempts, setBanSeconds])

  const saveThrottle = useAction(async () => {
    await saveLoginThrottle({
      body: {
        max_attempts: Number(maxAttempts),
        ban_seconds: Number(banSeconds),
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <Section
      title={t("admin.security.loginThrottling")}
      error={throttle.error ?? saveThrottle.error}
    >
      {current ? (
        <p className="text-sm text-muted-foreground">
          {t("admin.security.throttleStatus", {
            attempts: current.max_attempts,
            seconds: current.ban_seconds,
          })}
        </p>
      ) : null}
      <FormRow
        submit={t("admin.security.saveThrottle")}
        pending={saveThrottle.isPending}
        onSubmit={() => saveThrottle.mutate(undefined)}
      >
        <Field
          id="throttle-max"
          label={t("admin.security.maxAttempts")}
          type="number"
          value={maxAttempts}
          onChange={setMaxAttempts}
          required
        />
        <Field
          id="throttle-ban"
          label={t("admin.security.banSeconds")}
          type="number"
          value={banSeconds}
          onChange={setBanSeconds}
          required
        />
      </FormRow>
    </Section>
  )
}

/// Support access grants for the panel.
export function SupportAccessSettingsTab() {
  const { t } = useTranslation()
  const support = useList(["admin-settings", "support"], async () => {
    const { data } = await getSupportAccess({ throwOnError: true })

    return data ? [data] : []
  })
  const invalidate = [["admin-settings", "support"]]
  const [hours, setHours] = useText("24")
  const grantSupport = useAction(async () => {
    await grantSupportAccess({
      body: { hours: Number(hours) },
      throwOnError: true,
    })
  }, invalidate)
  const revokeSupport = useAction(async () => {
    await revokeSupportAccess({ throwOnError: true })
  }, invalidate)
  const record = support.data?.[0]

  return (
    <Section
      title={t("admin.security.supportAccess")}
      error={support.error ?? grantSupport.error ?? revokeSupport.error}
    >
      {record ? (
        <p className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <Badge variant={record.active ? "default" : "outline"}>
            {record.active
              ? t("admin.security.active")
              : t("admin.security.inactive")}
          </Badge>
          {record.revoked ? t("admin.security.revoked") : ""}
          {t("admin.security.expires", { time: record.expires_at })}
        </p>
      ) : null}
      {record?.token ? (
        <p className="text-xs break-all text-muted-foreground">
          {record.token}
        </p>
      ) : null}
      <FormRow
        submit={t("admin.security.grant")}
        pending={grantSupport.isPending}
        onSubmit={() => grantSupport.mutate(undefined)}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="support-hours">{t("admin.security.hours")}</Label>
          <Input
            id="support-hours"
            type="number"
            required
            value={hours}
            onChange={(event) => setHours(event.target.value)}
          />
        </div>
      </FormRow>
      <Button
        variant="destructive"
        size="sm"
        disabled={revokeSupport.isPending}
        onClick={() => revokeSupport.mutate(undefined)}
      >
        {t("admin.security.revoke")}
      </Button>
    </Section>
  )
}
