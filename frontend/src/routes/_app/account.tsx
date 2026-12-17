import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  createApiCredential,
  getEffectiveVirtAi,
  getVirtAiOverride,
  issueSsoToken,
  listApiCredentials,
  listUserSessions,
  revokeApiCredential,
  revokeUserSession,
  saveVirtAiOverride,
  setEmailTwoFactor,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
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
import {
  errorMessage,
  useBeginTwoFactor,
  useChangePassword,
  useConfirmTwoFactor,
  useDisableTwoFactor,
  useSession,
} from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/account")({
  component: AccountScreen,
})

function AccountScreen() {
  const session = useSession()
  const changePassword = useChangePassword()
  const beginTwoFactor = useBeginTwoFactor()
  const confirmTwoFactor = useConfirmTwoFactor()
  const disableTwoFactor = useDisableTwoFactor()

  const [currentPassword, setCurrentPassword] = useState("")
  const [newPassword, setNewPassword] = useState("")
  const [code, setCode] = useState("")
  const [emailFactor, setEmailFactor] = useState("false")

  const sessions = useList(["account", "sessions"], async () => {
    const { data } = await listUserSessions({ throwOnError: true })

    return data ?? []
  })
  const credentials = useList(["account", "credentials"], async () => {
    const { data } = await listApiCredentials({ throwOnError: true })

    return data ?? []
  })
  const override = useList(["account", "virtai-override"], async () => {
    const { data } = await getVirtAiOverride({ throwOnError: true })

    return data ? [data] : []
  })
  const effective = useList(["account", "virtai-effective"], async () => {
    try {
      const { data } = await getEffectiveVirtAi({ throwOnError: true })

      return data ? [data] : []
    } catch {
      return []
    }
  })

  const invalidate = [
    ["account", "sessions"],
    ["account", "credentials"],
    ["account", "virtai-override"],
    ["account", "virtai-effective"],
  ]

  const revokeSession = useAction(
    (id: string) => revokeUserSession({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const setEmailCode = useAction(async () => {
    await setEmailTwoFactor({
      body: { enabled: emailFactor === "true" },
      throwOnError: true,
    })
  }, invalidate)
  const [ssoToken, setSsoToken] = useState("")
  const issueSso = useAction(async () => {
    const { data } = await issueSsoToken({ throwOnError: true })
    setSsoToken(data?.token ?? "")
  }, invalidate)

  const [credentialScope, setCredentialScope] = useText("end_user")
  const [credentialMemo, setCredentialMemo] = useText()
  const [createdSecret, setCreatedSecret] = useState("")
  const createCredential = useAction(async () => {
    const { data } = await createApiCredential({
      body: {
        scope: credentialScope,
        memo: credentialMemo,
        logging: false,
        allowed_ips: [],
      },
      throwOnError: true,
    })
    setCreatedSecret(data?.secret ?? "")
  }, invalidate)
  const revokeCredential = useAction(
    (id: string) => revokeApiCredential({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [aiProvider, setAiProvider] = useText()
  const [aiModel, setAiModel] = useText()
  const [aiKey, setAiKey] = useText()
  const [aiEndpoint, setAiEndpoint] = useText()
  const saveOverride = useAction(async () => {
    await saveVirtAiOverride({
      body: {
        provider: aiProvider,
        model: aiModel,
        api_key: aiKey === "" ? null : aiKey,
        endpoint: aiEndpoint === "" ? null : aiEndpoint,
      },
      throwOnError: true,
    })
  }, invalidate)

  const account = session.data
  const active = account?.two_factor_active ?? false
  const ownOverride = override.data?.[0]
  const effectiveConfig = effective.data?.[0]

  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <h1 className="text-xl font-semibold">Account</h1>

      <Card>
        <CardHeader>
          <CardTitle>Password</CardTitle>
          <CardDescription>{account?.email}</CardDescription>
        </CardHeader>
        <CardContent>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              changePassword.mutate(
                { currentPassword, newPassword },
                {
                  onSuccess: () => {
                    setCurrentPassword("")
                    setNewPassword("")
                  },
                },
              )
            }}
          >
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="current">Current password</Label>
              <Input
                id="current"
                type="password"
                autoComplete="current-password"
                required
                value={currentPassword}
                onChange={(event) => setCurrentPassword(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="next">New password</Label>
              <Input
                id="next"
                type="password"
                autoComplete="new-password"
                required
                value={newPassword}
                onChange={(event) => setNewPassword(event.target.value)}
              />
            </div>

            {changePassword.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(changePassword.error)}
              </p>
            ) : null}
            {changePassword.isSuccess ? (
              <p role="status" className="text-sm text-emerald-600">
                Password changed.
              </p>
            ) : null}

            <Button type="submit" disabled={changePassword.isPending}>
              Change password
            </Button>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Two-factor authentication</CardTitle>
          <CardDescription>
            {active
              ? "Active. Enter a code to turn it off."
              : "Add a second factor from an authenticator app."}
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          {!active && beginTwoFactor.data === undefined ? (
            <Button
              disabled={beginTwoFactor.isPending}
              onClick={() => beginTwoFactor.mutate()}
            >
              Start activation
            </Button>
          ) : null}

          {beginTwoFactor.data ? (
            <>
              <p className="text-sm">
                Add this secret to your authenticator:{" "}
                <code className="rounded bg-muted px-1.5 py-0.5 text-xs">
                  {beginTwoFactor.data.secret}
                </code>
              </p>
              <p className="text-xs break-all text-muted-foreground">
                {beginTwoFactor.data.otpauth_uri}
              </p>
            </>
          ) : null}

          {!active && beginTwoFactor.data !== undefined ? (
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                confirmTwoFactor.mutate(code, {
                  onSuccess: () => setCode(""),
                })
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="confirm-code">Code from the app</Label>
                <Input
                  id="confirm-code"
                  inputMode="numeric"
                  required
                  value={code}
                  onChange={(event) => setCode(event.target.value)}
                />
              </div>
              {confirmTwoFactor.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(confirmTwoFactor.error)}
                </p>
              ) : null}
              <Button type="submit" disabled={confirmTwoFactor.isPending}>
                Confirm activation
              </Button>
            </form>
          ) : null}

          {active ? (
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                disableTwoFactor.mutate(code, {
                  onSuccess: () => setCode(""),
                })
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="disable-code">Code from the app</Label>
                <Input
                  id="disable-code"
                  inputMode="numeric"
                  required
                  value={code}
                  onChange={(event) => setCode(event.target.value)}
                />
              </div>
              {disableTwoFactor.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(disableTwoFactor.error)}
                </p>
              ) : null}
              <Button
                type="submit"
                variant="destructive"
                disabled={disableTwoFactor.isPending}
              >
                Turn off
              </Button>
            </form>
          ) : null}
        </CardContent>
      </Card>

      <Section
        title="Email second factor"
        description="Receive a single-use code by email after the password step."
        error={setEmailCode.error}
      >
        <FormRow
          submit="Save email factor"
          pending={setEmailCode.isPending}
          onSubmit={() => setEmailCode.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="email-factor"
              value={emailFactor}
              onChange={(event) => setEmailFactor(event.target.value)}
            >
              <SelectItem value="false">Disabled</SelectItem>
              <SelectItem value="true">Enabled</SelectItem>
            </Select>
          </div>
        </FormRow>
      </Section>

      <Section
        title="Single sign-on"
        description="Open consoles without a second login with an expiring handoff token."
        error={issueSso.error}
      >
        <Button
          variant="outline"
          disabled={issueSso.isPending}
          onClick={() => issueSso.mutate(undefined)}
        >
          Issue SSO token
        </Button>
        {ssoToken !== "" ? (
          <p className="text-xs break-all text-muted-foreground">{ssoToken}</p>
        ) : null}
      </Section>

      <Section
        title="Active sessions"
        error={sessions.error ?? revokeSession.error}
      >
        <DataTable
          rows={sessions.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Device", render: (row) => row.device },
            { header: "Address", render: (row) => row.address ?? "" },
            { header: "Kind", render: (row) => row.kind },
            {
              header: "Status",
              render: (row) => (
                <Badge tone={row.revoked ? "muted" : "success"}>
                  {row.revoked ? "revoked" : "active"}
                </Badge>
              ),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={revokeSession.isPending || row.revoked}
                  onClick={() => revokeSession.mutate(row.id)}
                >
                  Revoke
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="API credentials"
        error={
          credentials.error ?? createCredential.error ?? revokeCredential.error
        }
      >
        <FormRow
          submit="Create credential"
          pending={createCredential.isPending}
          onSubmit={() => createCredential.mutate(undefined)}
        >
          <Field
            id="account-credential-scope"
            label="Scope"
            value={credentialScope}
            onChange={setCredentialScope}
            required
          />
          <Field
            id="account-credential-memo"
            label="Memo"
            value={credentialMemo}
            onChange={setCredentialMemo}
          />
        </FormRow>
        {createdSecret !== "" ? (
          <p role="status" className="text-xs break-all text-emerald-600">
            Secret shown once: {createdSecret}
          </p>
        ) : null}
        <DataTable
          rows={credentials.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Key id", render: (row) => row.key_id },
            { header: "Scope", render: (row) => row.scope },
            { header: "Memo", render: (row) => row.memo },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={revokeCredential.isPending}
                  onClick={() => revokeCredential.mutate(row.id)}
                >
                  Revoke
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="VirtAI assistant"
        description="Bring your own provider key when the administrator allows it."
        error={saveOverride.error}
      >
        {ownOverride ? (
          <p className="text-sm text-muted-foreground">
            Override: {ownOverride.provider} {ownOverride.model}{" "}
            {ownOverride.has_api_key ? "(key stored)" : "(no key)"}
          </p>
        ) : effectiveConfig ? (
          <p className="text-sm text-muted-foreground">
            Using administrator settings: {effectiveConfig.provider}{" "}
            {effectiveConfig.model}
          </p>
        ) : null}
        <FormRow
          submit="Save override"
          pending={saveOverride.isPending}
          onSubmit={() => saveOverride.mutate(undefined)}
        >
          <Field
            id="override-provider"
            label="Provider"
            value={aiProvider}
            onChange={setAiProvider}
            required
          />
          <Field
            id="override-model"
            label="Model"
            value={aiModel}
            onChange={setAiModel}
          />
          <Field
            id="override-key"
            label="API key"
            type="password"
            value={aiKey}
            onChange={setAiKey}
          />
          <Field
            id="override-endpoint"
            label="Endpoint"
            value={aiEndpoint}
            onChange={setAiEndpoint}
          />
        </FormRow>
      </Section>
    </div>
  )
}
