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

/// LDAP authentication settings.
export function LdapSettingsTab() {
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
    <Section title="LDAP authentication" error={ldap.error ?? saveLdap.error}>
      {settings ? (
        <p className="text-sm text-muted-foreground">
          {settings.enabled ? "Enabled" : "Disabled"} for {settings.server}:
          {settings.port}
        </p>
      ) : null}
      <FormRow
        submit="Save LDAP"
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
          Enabled
        </label>
        <Field
          id="ldap-server"
          label="Server"
          value={server}
          onChange={setServer}
        />
        <Field
          id="ldap-port"
          label="Port"
          type="number"
          value={port}
          onChange={setPort}
          required
        />
        <Field
          id="ldap-bind-dn"
          label="Bind DN"
          value={bindDn}
          onChange={setBindDn}
        />
        <Field
          id="ldap-bind-password"
          label="Bind password"
          type="password"
          value={bindPassword}
          onChange={setBindPassword}
        />
        <Field
          id="ldap-search-base"
          label="User search base"
          value={searchBase}
          onChange={setSearchBase}
        />
        <label htmlFor="ldap-tls" className="flex items-center gap-2 text-sm">
          <Switch id="ldap-tls" checked={useTls} onCheckedChange={setUseTls} />
          Use TLS
        </label>
      </FormRow>
    </Section>
  )
}

/// Login throttling policy.
export function LoginThrottleSettingsTab() {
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
      title="Login throttling"
      error={throttle.error ?? saveThrottle.error}
    >
      {current ? (
        <p className="text-sm text-muted-foreground">
          Current: {current.max_attempts} attempts, {current.ban_seconds}s ban
        </p>
      ) : null}
      <FormRow
        submit="Save throttle"
        pending={saveThrottle.isPending}
        onSubmit={() => saveThrottle.mutate(undefined)}
      >
        <Field
          id="throttle-max"
          label="Max attempts"
          type="number"
          value={maxAttempts}
          onChange={setMaxAttempts}
          required
        />
        <Field
          id="throttle-ban"
          label="Ban seconds"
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
      title="Support access"
      error={support.error ?? grantSupport.error ?? revokeSupport.error}
    >
      {record ? (
        <p className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <Badge variant={record.active ? "default" : "outline"}>
            {record.active ? "Active" : "Inactive"}
          </Badge>
          {record.revoked ? "revoked · " : ""}
          expires {record.expires_at}
        </p>
      ) : null}
      {record?.token ? (
        <p className="text-xs break-all text-muted-foreground">
          {record.token}
        </p>
      ) : null}
      <FormRow
        submit="Grant access"
        pending={grantSupport.isPending}
        onSubmit={() => grantSupport.mutate(undefined)}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="support-hours">Hours</Label>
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
        Revoke access
      </Button>
    </Section>
  )
}
