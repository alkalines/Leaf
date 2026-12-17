import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  getLdapSettings,
  getSocialLoginSettings,
  listPanelBackups,
  listRoles,
  listUserSessions,
  saveLdapSettings,
  saveSocialLoginSettings,
} from "@/client"
import { Select, SelectItem } from "@/components/ui/select"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { requireAdminResource } from "@/features/sessions/guard"

export const Route = createFileRoute("/_app/admin/security")({
  beforeLoad: async ({ context }) => {
    await requireAdminResource(context.queryClient, "settings")
  },
  component: SecurityScreen,
})

function SecurityScreen() {
  const ldap = useList(["security", "ldap"], async () => {
    const { data } = await getLdapSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const social = useList(["security", "social"], async () => {
    const { data } = await getSocialLoginSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const roles = useList(["security", "roles"], async () => {
    const { data } = await listRoles({ throwOnError: true })

    return data?.data ?? []
  })
  const sessions = useList(["security", "sessions"], async () => {
    const { data } = await listUserSessions({ throwOnError: true })

    return data ?? []
  })
  const backups = useList(["security", "panel-backups"], async () => {
    const { data } = await listPanelBackups({ throwOnError: true })

    return data ?? []
  })

  const invalidate = [
    ["security", "ldap"],
    ["security", "social"],
    ["security", "roles"],
    ["security", "sessions"],
    ["security", "panel-backups"],
  ]

  const [ldapEnabled, setLdapEnabled] = useState("false")
  const [ldapServer, setLdapServer] = useText()
  const [ldapPort, setLdapPort] = useText("389")
  const [ldapBindDn, setLdapBindDn] = useText()
  const [ldapBindPassword, setLdapBindPassword] = useText()
  const [ldapSearchBase, setLdapSearchBase] = useText()
  const [ldapTls, setLdapTls] = useState("false")
  const saveLdap = useAction(async () => {
    await saveLdapSettings({
      body: {
        enabled: ldapEnabled === "true",
        server: ldapServer,
        port: Number(ldapPort),
        bind_dn: ldapBindDn,
        bind_password: ldapBindPassword === "" ? null : ldapBindPassword,
        user_search_base: ldapSearchBase,
        use_tls: ldapTls === "true",
      },
      throwOnError: true,
    })
  }, invalidate)

  const [socialEnabled, setSocialEnabled] = useState("false")
  const [socialClientId, setSocialClientId] = useText()
  const [socialClientSecret, setSocialClientSecret] = useText()
  const [socialCallback, setSocialCallback] = useText()
  const saveSocial = useAction(async () => {
    await saveSocialLoginSettings({
      body: {
        enabled: socialEnabled === "true",
        client_id: socialClientId,
        client_secret: socialClientSecret,
        callback_url: socialCallback,
      },
      throwOnError: true,
    })
  }, invalidate)

  const ldapSettings = ldap.data?.[0]
  const socialSettings = social.data?.[0]

  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">Security</h1>

      <Section title="LDAP authentication" error={ldap.error ?? saveLdap.error}>
        {ldapSettings ? (
          <p className="text-sm text-muted-foreground">
            {ldapSettings.enabled ? "Enabled" : "Disabled"} for{" "}
            {ldapSettings.server}:{ldapSettings.port}
          </p>
        ) : null}
        <FormRow
          submit="Save LDAP"
          pending={saveLdap.isPending}
          onSubmit={() => saveLdap.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="ldap-enabled"
              value={ldapEnabled}
              onChange={(event) => setLdapEnabled(event.target.value)}
            >
              <SelectItem value="false">Disabled</SelectItem>
              <SelectItem value="true">Enabled</SelectItem>
            </Select>
          </div>
          <Field
            id="ldap-server"
            label="Server"
            value={ldapServer}
            onChange={setLdapServer}
          />
          <Field
            id="ldap-port"
            label="Port"
            type="number"
            value={ldapPort}
            onChange={setLdapPort}
            required
          />
          <Field
            id="ldap-bind-dn"
            label="Bind DN"
            value={ldapBindDn}
            onChange={setLdapBindDn}
          />
          <Field
            id="ldap-bind-password"
            label="Bind password"
            type="password"
            value={ldapBindPassword}
            onChange={setLdapBindPassword}
          />
          <Field
            id="ldap-search-base"
            label="User search base"
            value={ldapSearchBase}
            onChange={setLdapSearchBase}
          />
          <div className="flex flex-col gap-1.5">
            <Select
              id="ldap-tls"
              value={ldapTls}
              onChange={(event) => setLdapTls(event.target.value)}
            >
              <SelectItem value="false">Plain</SelectItem>
              <SelectItem value="true">TLS</SelectItem>
            </Select>
          </div>
        </FormRow>
      </Section>

      <Section title="Social login" error={social.error ?? saveSocial.error}>
        {socialSettings ? (
          <p className="text-sm text-muted-foreground">
            {socialSettings.enabled ? "Enabled" : "Disabled"} with client{" "}
            {socialSettings.client_id}
          </p>
        ) : null}
        <FormRow
          submit="Save social login"
          pending={saveSocial.isPending}
          onSubmit={() => saveSocial.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="social-enabled"
              value={socialEnabled}
              onChange={(event) => setSocialEnabled(event.target.value)}
            >
              <SelectItem value="false">Disabled</SelectItem>
              <SelectItem value="true">Enabled</SelectItem>
            </Select>
          </div>
          <Field
            id="social-client-id"
            label="Client id"
            value={socialClientId}
            onChange={setSocialClientId}
          />
          <Field
            id="social-client-secret"
            label="Client secret"
            type="password"
            value={socialClientSecret}
            onChange={setSocialClientSecret}
          />
          <Field
            id="social-callback"
            label="Callback URL"
            value={socialCallback}
            onChange={setSocialCallback}
          />
        </FormRow>
      </Section>

      <Section title="Roles" error={roles.error}>
        <DataTable
          rows={roles.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Permissions",
              render: (row) => row.permissions.join(", "),
            },
            {
              header: "Restricted to nodes",
              render: (row) => (row.restricted_to_nodes ? "yes" : "no"),
            },
          ]}
        />
      </Section>

      <Section title="Sessions" error={sessions.error}>
        <DataTable
          rows={sessions.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Device", render: (row) => row.device },
            { header: "Address", render: (row) => row.address ?? "" },
            { header: "Kind", render: (row) => row.kind },
            {
              header: "Status",
              render: (row) => (row.revoked ? "revoked" : "active"),
            },
            { header: "Created", render: (row) => row.created_at },
          ]}
        />
      </Section>

      <Section title="Panel backups" error={backups.error}>
        <DataTable
          rows={backups.data ?? []}
          rowKey={(row, index) => `${row.created_at}-${index}`}
          columns={[
            { header: "Created", render: (row) => row.created_at },
            { header: "Location", render: (row) => row.location },
            { header: "Size", render: (row) => row.size_bytes },
          ]}
        />
      </Section>
    </div>
  )
}
