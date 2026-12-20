import { useEffect, useState } from "react"
import { getLdapSettings, saveLdapSettings } from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useAction, useList, useText } from "@/features/admin/kit"

/// LDAP directory authentication card for the Authentication settings page.
export function LdapSettings() {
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
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        saveLdap.mutate(undefined)
      }}
    >
      <SettingsGroup
        title="LDAP directory"
        description="Authenticate accounts against an LDAP directory."
        error={ldap.error ?? saveLdap.error}
      >
        <SettingsRow
          title="Enabled"
          description="Allow sign-in against the LDAP directory."
          htmlFor="ldap-enabled"
        >
          <Switch
            id="ldap-enabled"
            aria-label="LDAP enabled"
            checked={enabled}
            onCheckedChange={setEnabled}
          />
        </SettingsRow>
        <SettingsRow
          title="Server"
          description="LDAP server hostname or address."
          htmlFor="ldap-server"
        >
          <Input
            id="ldap-server"
            value={server}
            onChange={(event) => setServer(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Port"
          description="LDAP server port."
          htmlFor="ldap-port"
        >
          <Input
            id="ldap-port"
            type="number"
            className="w-28"
            value={port}
            required
            onChange={(event) => setPort(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Bind DN"
          description="Distinguished name used to bind to the directory."
          htmlFor="ldap-bind-dn"
        >
          <Input
            id="ldap-bind-dn"
            value={bindDn}
            onChange={(event) => setBindDn(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Bind password"
          description="Leave blank to keep the stored password."
          htmlFor="ldap-bind-password"
        >
          <Input
            id="ldap-bind-password"
            type="password"
            value={bindPassword}
            onChange={(event) => setBindPassword(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="User search base"
          description="Directory subtree searched for user entries."
          htmlFor="ldap-search-base"
        >
          <Input
            id="ldap-search-base"
            value={searchBase}
            onChange={(event) => setSearchBase(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Use TLS"
          description="Connect to the directory over TLS."
          htmlFor="ldap-tls"
        >
          <Switch
            id="ldap-tls"
            aria-label="LDAP TLS enabled"
            checked={useTls}
            onCheckedChange={setUseTls}
          />
        </SettingsRow>
      </SettingsGroup>

      <div>
        <Button type="submit" disabled={saveLdap.isPending}>
          {saveLdap.isPending ? "Saving..." : "Save LDAP"}
        </Button>
      </div>
    </form>
  )
}
