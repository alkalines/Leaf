import { useEffect, useState } from "react"
import {
  getLdapSettings,
  getLoginThrottle,
  saveLdapSettings,
  saveLoginThrottle,
} from "@/client"
import { SettingsGroup } from "@/components/interface/primitives"
import { Switch } from "@/components/ui/switch"
import {
  Field,
  FormRow,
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
    <SettingsGroup
      title="LDAP authentication"
      surfaceClassName="flex flex-col gap-4 p-4"
      error={ldap.error ?? saveLdap.error}
    >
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
    </SettingsGroup>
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
    <SettingsGroup
      title="Login throttling"
      surfaceClassName="flex flex-col gap-4 p-4"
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
    </SettingsGroup>
  )
}
