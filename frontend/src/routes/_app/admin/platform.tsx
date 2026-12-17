import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  assignAcl,
  createAcl,
  createApiCredential,
  createEmailTemplate,
  createMcpKey,
  createNotice,
  createRecipe,
  createUserPlan,
  createVpsPlan,
  deleteAcl,
  deleteNotice,
  deleteRecipe,
  deleteVpsPlan,
  getBranding,
  getEmailSettings,
  getLoginThrottle,
  getMcpConfiguration,
  getMcpSettings,
  getVirtAiSettings,
  listAcls,
  listApiCredentials,
  listEmailTemplates,
  listHooks,
  listNotices,
  listRecipes,
  listUserPlans,
  listVpsPlans,
  registerHook,
  revokeApiCredential,
  revokeMcpKey,
  rotateMcpKey,
  saveBranding,
  saveEmailSettings,
  saveLoginThrottle,
  saveVirtAiSettings,
  sendMail,
  setMcpEnabled,
  testMailTransport,
  unregisterHook,
  updateAcl,
  updateApiCredential,
  updateEmailTemplate,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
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

export const Route = createFileRoute("/_app/admin/platform")({
  beforeLoad: async ({ context }) => {
    await requireAdminResource(context.queryClient, "plans")
  },
  component: PlatformScreen,
})

function PlatformScreen() {
  const vpsPlans = useList(["platform", "vps-plans"], async () => {
    const { data } = await listVpsPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const userPlans = useList(["platform", "user-plans"], async () => {
    const { data } = await listUserPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const acls = useList(["platform", "acls"], async () => {
    const { data } = await listAcls({ throwOnError: true })

    return data ?? []
  })
  const credentials = useList(["platform", "credentials"], async () => {
    const { data } = await listApiCredentials({ throwOnError: true })

    return data ?? []
  })
  const notices = useList(["platform", "notices"], async () => {
    const { data } = await listNotices({ throwOnError: true })

    return data ?? []
  })
  const templates = useList(["platform", "email-templates"], async () => {
    const { data } = await listEmailTemplates({ throwOnError: true })

    return data ?? []
  })
  const recipes = useList(["platform", "recipes"], async () => {
    const { data } = await listRecipes({ throwOnError: true })

    return data?.data ?? []
  })
  const hooks = useList(["platform", "hooks"], async () => {
    const { data } = await listHooks({
      query: { point: "pre_create_server" },
      throwOnError: true,
    })

    return data ?? []
  })

  const emailSettings = useList(["platform", "email-settings"], async () => {
    const { data } = await getEmailSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const branding = useList(["platform", "branding"], async () => {
    const { data } = await getBranding({ throwOnError: true })

    return data ? [data] : []
  })
  const throttle = useList(["platform", "throttle"], async () => {
    const { data } = await getLoginThrottle({ throwOnError: true })

    return data ? [data] : []
  })
  const virtai = useList(["platform", "virtai"], async () => {
    const { data } = await getVirtAiSettings({ throwOnError: true })

    return data ? [data] : []
  })

  const mcpSettings = useList(["platform", "mcp-settings"], async () => {
    const { data } = await getMcpSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const mcpConfiguration = useList(["platform", "mcp-config"], async () => {
    const { data } = await getMcpConfiguration({ throwOnError: true })

    return data ? [data] : []
  })

  const invalidate = [
    ["platform", "vps-plans"],
    ["platform", "user-plans"],
    ["platform", "acls"],
    ["platform", "credentials"],
    ["platform", "notices"],
    ["platform", "email-templates"],
    ["platform", "recipes"],
    ["platform", "hooks"],
    ["platform", "email-settings"],
    ["platform", "branding"],
    ["platform", "throttle"],
    ["platform", "virtai"],
    ["platform", "mcp-settings"],
    ["platform", "mcp-config"],
  ]

  const removeVpsPlan = useAction(
    (id: string) => deleteVpsPlan({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeAcl = useAction(
    (id: string) => deleteAcl({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const revokeCredential = useAction(
    (id: string) => revokeApiCredential({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeNotice = useAction(
    (id: string) => deleteNotice({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeRecipe = useAction(
    (id: string) => deleteRecipe({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeHook = useAction(
    (input: { point: string; extension: string }) =>
      unregisterHook({
        path: { point: input.point, extension: input.extension },
        throwOnError: true,
      }),
    invalidate,
  )
  const resetTemplate = useAction(
    (id: string) =>
      updateEmailTemplate({
        path: { id },
        body: { subject: "Reset", body: "Reset" },
        throwOnError: true,
      }),
    invalidate,
  )
  const testTransport = useAction(async () => {
    await testMailTransport({ throwOnError: true })
  }, invalidate)
  const sendTestMail = useAction(async () => {
    await sendMail({
      body: { subject: "Test", body: "Test message", user_id: null },
      throwOnError: true,
    })
  }, invalidate)
  const [aclTarget, setAclTarget] = useState("")
  const [aclAccount, setAclAccount] = useText()
  const [credentialTarget, setCredentialTarget] = useState("")
  const [credentialTargetMemo, setCredentialTargetMemo] = useText()
  const [aclEditTarget, setAclEditTarget] = useState("")
  const [aclEditResources, setAclEditResources] = useText()
  const updateCredentialMeta = useAction(async () => {
    await updateApiCredential({
      path: { id: credentialTarget },
      body: { memo: credentialTargetMemo },
      throwOnError: true,
    })
  }, invalidate)
  const updateAclResources = useAction(async () => {
    await updateAcl({
      path: { id: aclEditTarget },
      body: {
        resources: aclEditResources
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
      },
      throwOnError: true,
    })
  }, invalidate)
  const assignAclAccount = useAction(async () => {
    await assignAcl({
      path: { id: aclTarget },
      body: { account_id: aclAccount },
      throwOnError: true,
    })
  }, invalidate)

  const [vpsPlanName, setVpsPlanName] = useText()
  const [vpsPlanCores, setVpsPlanCores] = useText("1")
  const [vpsPlanMemory, setVpsPlanMemory] = useText("1024")
  const [vpsPlanDisk, setVpsPlanDisk] = useText("10")
  const [vpsPlanBandwidth, setVpsPlanBandwidth] = useText("1000")
  const [vpsPlanReinstall, setVpsPlanReinstall] = useText("0")
  const createVpsPlanAction = useAction(async () => {
    await createVpsPlan({
      body: {
        name: vpsPlanName,
        reinstall_limit: Number(vpsPlanReinstall),
        resources: {
          cores: Number(vpsPlanCores),
          memory_mb: Number(vpsPlanMemory),
          disk_gb: Number(vpsPlanDisk),
          bandwidth_gb: Number(vpsPlanBandwidth),
        },
      },
      throwOnError: true,
    })
  }, invalidate)

  const [userPlanName, setUserPlanName] = useText()
  const createUserPlanAction = useAction(async () => {
    await createUserPlan({
      body: { name: userPlanName, caps: {} },
      throwOnError: true,
    })
  }, invalidate)

  const [aclName, setAclName] = useText()
  const [aclResources, setAclResources] = useText()
  const createAclAction = useAction(async () => {
    await createAcl({
      body: {
        name: aclName,
        resources: aclResources
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
      },
      throwOnError: true,
    })
  }, invalidate)

  const [credentialScope, setCredentialScope] = useText("end_user")
  const [credentialMemo, setCredentialMemo] = useText()
  const createCredentialAction = useAction(async () => {
    await createApiCredential({
      body: {
        scope: credentialScope,
        memo: credentialMemo,
        logging: false,
        allowed_ips: [],
      },
      throwOnError: true,
    })
  }, invalidate)

  const [noticeTitle, setNoticeTitle] = useText()
  const [noticeBody, setNoticeBody] = useText()
  const createNoticeAction = useAction(async () => {
    await createNotice({
      body: { title: noticeTitle, body: noticeBody, audience: "all" },
      throwOnError: true,
    })
  }, invalidate)

  const [templateKind, setTemplateKind] = useText("password_reset")
  const [templateSubject, setTemplateSubject] = useText()
  const [templateBody, setTemplateBody] = useText()
  const createTemplateAction = useAction(async () => {
    await createEmailTemplate({
      body: {
        kind: templateKind,
        subject: templateSubject,
        body: templateBody,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [recipeName, setRecipeName] = useText()
  const [recipeScript, setRecipeScript] = useText()
  const [recipeDescription, setRecipeDescription] = useText()
  const createRecipeAction = useAction(async () => {
    await createRecipe({
      body: {
        name: recipeName,
        script: recipeScript,
        description: recipeDescription,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [hookPoint, setHookPoint] = useText("server_create")
  const [hookExtension, setHookExtension] = useText()
  const [hookPriority, setHookPriority] = useText("0")
  const registerHookAction = useAction(async () => {
    await registerHook({
      body: {
        point: hookPoint,
        extension: hookExtension,
        priority: Number(hookPriority),
      },
      throwOnError: true,
    })
  }, invalidate)

  const email = emailSettings.data?.[0]
  const [mailFrom, setMailFrom] = useText()
  const [mailTransport, setMailTransport] = useText("smtp")
  const [mailHost, setMailHost] = useText()
  const [mailPort, setMailPort] = useText("587")
  const [mailUsername, setMailUsername] = useText()
  const [mailPassword, setMailPassword] = useText()
  const saveMail = useAction(async () => {
    await saveEmailSettings({
      body: {
        from_address: mailFrom,
        transport: mailTransport,
        host: mailHost,
        port: Number(mailPort),
        username: mailUsername,
        password_ciphertext: mailPassword,
      },
      throwOnError: true,
    })
  }, invalidate)

  const brand = branding.data?.[0]
  const [siteName, setSiteName] = useText()
  const [logoUrl, setLogoUrl] = useText()
  const [faviconUrl, setFaviconUrl] = useText()
  const [footer, setFooter] = useText()
  const [defaultTheme, setDefaultTheme] = useText("light")
  const [defaultLanguage, setDefaultLanguage] = useText("en")
  const saveBrand = useAction(async () => {
    await saveBranding({
      body: {
        site_name: siteName,
        logo_url: logoUrl === "" ? null : logoUrl,
        favicon_url: faviconUrl === "" ? null : faviconUrl,
        footer_copyright: footer,
        default_theme: defaultTheme,
        default_language: defaultLanguage,
      },
      throwOnError: true,
    })
  }, invalidate)

  const throttleValues = throttle.data?.[0]
  const [maxAttempts, setMaxAttempts] = useText("5")
  const [banSeconds, setBanSeconds] = useText("900")
  const saveThrottleAction = useAction(async () => {
    await saveLoginThrottle({
      body: {
        max_attempts: Number(maxAttempts),
        ban_seconds: Number(banSeconds),
      },
      throwOnError: true,
    })
  }, invalidate)

  const ai = virtai.data?.[0]
  const [aiEnabled, setAiEnabled] = useState("false")
  const [aiProvider, setAiProvider] = useText("openai")
  const [aiModel, setAiModel] = useText()
  const [aiKey, setAiKey] = useText()
  const [aiEndpoint, setAiEndpoint] = useText()
  const [aiBotName, setAiBotName] = useText()
  const [aiByok, setAiByok] = useState("false")
  const saveAi = useAction(async () => {
    await saveVirtAiSettings({
      body: {
        enabled: aiEnabled === "true",
        provider: aiProvider,
        model: aiModel,
        api_key: aiKey === "" ? null : aiKey,
        endpoint: aiEndpoint === "" ? null : aiEndpoint,
        bot_name: aiBotName,
        allow_byok: aiByok === "true",
      },
      throwOnError: true,
    })
  }, invalidate)

  const mcp = mcpSettings.data?.[0]
  const mcpConfig = mcpConfiguration.data?.[0]
  const [mcpEnabled, setMcpEnabledValue] = useState("false")
  const [mcpTools, setMcpTools] = useText()
  const [mcpSecret, setMcpSecret] = useState("")
  const [rotatedSecret, setRotatedSecret] = useState("")
  const toggleMcp = useAction(async () => {
    await setMcpEnabled({
      body: { enabled: mcpEnabled === "true" },
      throwOnError: true,
    })
  }, invalidate)
  const createMcpKeyAction = useAction(async () => {
    const { data } = await createMcpKey({
      body: {
        owner_id: null,
        tools: mcpTools
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
      },
      throwOnError: true,
    })
    setMcpSecret(data?.secret ?? "")
  }, invalidate)
  const revokeMcpKeyAction = useAction(
    (id: string) => revokeMcpKey({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const rotateMcpKeyAction = useAction(async (id: string) => {
    const { data } = await rotateMcpKey({ path: { id }, throwOnError: true })
    setRotatedSecret((data as { secret?: string } | undefined)?.secret ?? "")
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">Platform</h1>

      <Section
        title="VPS plans"
        error={
          vpsPlans.error ?? createVpsPlanAction.error ?? removeVpsPlan.error
        }
      >
        <FormRow
          submit="Create plan"
          pending={createVpsPlanAction.isPending}
          onSubmit={() => createVpsPlanAction.mutate(undefined)}
        >
          <Field
            id="vps-plan-name"
            label="Name"
            value={vpsPlanName}
            onChange={setVpsPlanName}
            required
          />
          <Field
            id="vps-plan-cores"
            label="Cores"
            type="number"
            value={vpsPlanCores}
            onChange={setVpsPlanCores}
            required
          />
          <Field
            id="vps-plan-memory"
            label="Memory MB"
            type="number"
            value={vpsPlanMemory}
            onChange={setVpsPlanMemory}
            required
          />
          <Field
            id="vps-plan-disk"
            label="Disk GB"
            type="number"
            value={vpsPlanDisk}
            onChange={setVpsPlanDisk}
            required
          />
          <Field
            id="vps-plan-bandwidth"
            label="Bandwidth GB"
            type="number"
            value={vpsPlanBandwidth}
            onChange={setVpsPlanBandwidth}
            required
          />
          <Field
            id="vps-plan-reinstall"
            label="Reinstall limit"
            type="number"
            value={vpsPlanReinstall}
            onChange={setVpsPlanReinstall}
            required
          />
        </FormRow>
        <DataTable
          rows={vpsPlans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Cores", render: (row) => row.resources.cores },
            { header: "Memory", render: (row) => row.resources.memory_mb },
            { header: "Disk", render: (row) => row.resources.disk_gb },
            {
              header: "Enabled",
              render: (row) => (row.enabled ? "yes" : "no"),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeVpsPlan.isPending}
                  onClick={() => removeVpsPlan.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="User plans"
        error={userPlans.error ?? createUserPlanAction.error}
      >
        <FormRow
          submit="Create user plan"
          pending={createUserPlanAction.isPending}
          onSubmit={() => createUserPlanAction.mutate(undefined)}
        >
          <Field
            id="user-plan-name"
            label="Name"
            value={userPlanName}
            onChange={setUserPlanName}
            required
          />
        </FormRow>
        <DataTable
          rows={userPlans.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            {
              header: "Max servers",
              render: (row) => row.caps.max_servers ?? "unlimited",
            },
          ]}
        />
      </Section>

      <Section
        title="ACLs"
        error={
          acls.error ??
          createAclAction.error ??
          removeAcl.error ??
          assignAclAccount.error ??
          updateAclResources.error
        }
      >
        <FormRow
          submit="Create ACL"
          pending={createAclAction.isPending}
          onSubmit={() => createAclAction.mutate(undefined)}
        >
          <Field
            id="acl-name"
            label="Name"
            value={aclName}
            onChange={setAclName}
            required
          />
          <Field
            id="acl-resources"
            label="Resources (comma separated)"
            value={aclResources}
            onChange={setAclResources}
            required
          />
        </FormRow>
        <FormRow
          submit="Assign ACL"
          pending={assignAclAccount.isPending}
          onSubmit={() => assignAclAccount.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="acl-assign"
              value={aclTarget}
              onChange={(event) => setAclTarget(event.target.value)}
            >
              <SelectItem value="">Pick an ACL</SelectItem>
              {(acls.data ?? []).map((acl) => (
                <SelectItem key={acl.id} value={acl.id}>
                  {acl.name}
                </SelectItem>
              ))}
            </Select>
          </div>
          <Field
            id="acl-account"
            label="Account id"
            value={aclAccount}
            onChange={setAclAccount}
            required
          />
        </FormRow>
        <FormRow
          submit="Edit resources"
          pending={updateAclResources.isPending}
          onSubmit={() => updateAclResources.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="acl-edit"
              value={aclEditTarget}
              onChange={(event) => setAclEditTarget(event.target.value)}
            >
              <SelectItem value="">Pick an ACL</SelectItem>
              {(acls.data ?? []).map((acl) => (
                <SelectItem key={acl.id} value={acl.id}>
                  {acl.name}
                </SelectItem>
              ))}
            </Select>
          </div>
          <Field
            id="acl-edit-resources"
            label="Resources (comma separated)"
            value={aclEditResources}
            onChange={setAclEditResources}
            required
          />
        </FormRow>
        <DataTable
          rows={acls.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Resources", render: (row) => row.resources.join(", ") },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeAcl.isPending}
                  onClick={() => removeAcl.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="API credentials"
        error={
          credentials.error ??
          createCredentialAction.error ??
          revokeCredential.error ??
          updateCredentialMeta.error
        }
      >
        <FormRow
          submit="Create credential"
          pending={createCredentialAction.isPending}
          onSubmit={() => createCredentialAction.mutate(undefined)}
        >
          <Field
            id="credential-scope"
            label="Scope"
            value={credentialScope}
            onChange={setCredentialScope}
            required
          />
          <Field
            id="credential-memo"
            label="Memo"
            value={credentialMemo}
            onChange={setCredentialMemo}
          />
        </FormRow>
        <FormRow
          submit="Update memo"
          pending={updateCredentialMeta.isPending}
          onSubmit={() => updateCredentialMeta.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="credential-target"
              value={credentialTarget}
              onChange={(event) => setCredentialTarget(event.target.value)}
            >
              <SelectItem value="">Pick a credential</SelectItem>
              {(credentials.data ?? []).map((credential) => (
                <SelectItem key={credential.id} value={credential.id}>
                  {credential.key_id}
                </SelectItem>
              ))}
            </Select>
          </div>
          <Field
            id="credential-target-memo"
            label="Memo"
            value={credentialTargetMemo}
            onChange={setCredentialTargetMemo}
          />
        </FormRow>
        <DataTable
          rows={credentials.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Key id", render: (row) => row.key_id },
            { header: "Scope", render: (row) => row.scope },
            { header: "Memo", render: (row) => row.memo },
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
        title="Notices"
        error={notices.error ?? createNoticeAction.error ?? removeNotice.error}
      >
        <FormRow
          submit="Create notice"
          pending={createNoticeAction.isPending}
          onSubmit={() => createNoticeAction.mutate(undefined)}
        >
          <Field
            id="notice-title"
            label="Title"
            value={noticeTitle}
            onChange={setNoticeTitle}
            required
          />
          <Field
            id="notice-body"
            label="Body"
            value={noticeBody}
            onChange={setNoticeBody}
            required
          />
        </FormRow>
        <DataTable
          rows={notices.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Title", render: (row) => row.title },
            { header: "Body", render: (row) => row.body },
            {
              header: "Active",
              render: (row) => (row.active ? "yes" : "no"),
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeNotice.isPending}
                  onClick={() => removeNotice.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Email templates"
        error={
          templates.error ?? createTemplateAction.error ?? resetTemplate.error
        }
      >
        <FormRow
          submit="Create template"
          pending={createTemplateAction.isPending}
          onSubmit={() => createTemplateAction.mutate(undefined)}
        >
          <Field
            id="template-kind"
            label="Kind"
            value={templateKind}
            onChange={setTemplateKind}
            required
          />
          <Field
            id="template-subject"
            label="Subject"
            value={templateSubject}
            onChange={setTemplateSubject}
            required
          />
          <Field
            id="template-body"
            label="Body"
            value={templateBody}
            onChange={setTemplateBody}
            required
          />
        </FormRow>
        <DataTable
          rows={templates.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Kind", render: (row) => row.kind },
            { header: "Subject", render: (row) => row.subject },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={resetTemplate.isPending}
                  onClick={() => resetTemplate.mutate(row.id)}
                >
                  Reset
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Mail settings"
        error={saveMail.error ?? testTransport.error ?? sendTestMail.error}
      >
        {email ? (
          <p className="text-sm text-muted-foreground">
            Current sender: {email.from_address} ({email.transport})
          </p>
        ) : null}
        <FormRow
          submit="Save mail settings"
          pending={saveMail.isPending}
          onSubmit={() => saveMail.mutate(undefined)}
        >
          <Field
            id="mail-from"
            label="From address"
            value={mailFrom}
            onChange={setMailFrom}
            required
          />
          <Field
            id="mail-transport"
            label="Transport"
            value={mailTransport}
            onChange={setMailTransport}
            required
          />
          <Field
            id="mail-host"
            label="Host"
            value={mailHost}
            onChange={setMailHost}
          />
          <Field
            id="mail-port"
            label="Port"
            type="number"
            value={mailPort}
            onChange={setMailPort}
          />
          <Field
            id="mail-username"
            label="Username"
            value={mailUsername}
            onChange={setMailUsername}
          />
          <Field
            id="mail-password"
            label="Password"
            type="password"
            value={mailPassword}
            onChange={setMailPassword}
          />
        </FormRow>
        <div className="flex gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={testTransport.isPending}
            onClick={() => testTransport.mutate(undefined)}
          >
            Test transport
          </Button>
          <Button
            variant="outline"
            size="sm"
            disabled={sendTestMail.isPending}
            onClick={() => sendTestMail.mutate(undefined)}
          >
            Send test mail
          </Button>
        </div>
      </Section>

      <Section title="Branding" error={saveBrand.error}>
        {brand ? (
          <p className="text-sm text-muted-foreground">
            Current site name: {brand.site_name}
          </p>
        ) : null}
        <FormRow
          submit="Save branding"
          pending={saveBrand.isPending}
          onSubmit={() => saveBrand.mutate(undefined)}
        >
          <Field
            id="brand-site-name"
            label="Site name"
            value={siteName}
            onChange={setSiteName}
            required
          />
          <Field
            id="brand-logo"
            label="Logo URL"
            value={logoUrl}
            onChange={setLogoUrl}
          />
          <Field
            id="brand-favicon"
            label="Favicon URL"
            value={faviconUrl}
            onChange={setFaviconUrl}
          />
          <Field
            id="brand-footer"
            label="Footer copyright"
            value={footer}
            onChange={setFooter}
          />
          <Field
            id="brand-theme"
            label="Default theme"
            value={defaultTheme}
            onChange={setDefaultTheme}
          />
          <Field
            id="brand-language"
            label="Default language"
            value={defaultLanguage}
            onChange={setDefaultLanguage}
          />
        </FormRow>
      </Section>

      <Section title="Login throttle" error={saveThrottleAction.error}>
        {throttleValues ? (
          <p className="text-sm text-muted-foreground">
            Current: {throttleValues.max_attempts} attempts,{" "}
            {throttleValues.ban_seconds}s ban
          </p>
        ) : null}
        <FormRow
          submit="Save throttle"
          pending={saveThrottleAction.isPending}
          onSubmit={() => saveThrottleAction.mutate(undefined)}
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

      <Section title="VirtAI" error={saveAi.error}>
        {ai ? (
          <p className="text-sm text-muted-foreground">
            Current: {ai.provider} {ai.model}{" "}
            {ai.has_api_key ? "(key stored)" : "(no key)"}
          </p>
        ) : null}
        <FormRow
          submit="Save VirtAI"
          pending={saveAi.isPending}
          onSubmit={() => saveAi.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="ai-enabled"
              value={aiEnabled}
              onChange={(event) => setAiEnabled(event.target.value)}
            >
              <SelectItem value="false">Disabled</SelectItem>
              <SelectItem value="true">Enabled</SelectItem>
            </Select>
          </div>
          <Field
            id="ai-provider"
            label="Provider"
            value={aiProvider}
            onChange={setAiProvider}
            required
          />
          <Field
            id="ai-model"
            label="Model"
            value={aiModel}
            onChange={setAiModel}
          />
          <Field
            id="ai-key"
            label="API key"
            type="password"
            value={aiKey}
            onChange={setAiKey}
          />
          <Field
            id="ai-endpoint"
            label="Endpoint"
            value={aiEndpoint}
            onChange={setAiEndpoint}
          />
          <Field
            id="ai-bot-name"
            label="Bot name"
            value={aiBotName}
            onChange={setAiBotName}
          />
          <div className="flex flex-col gap-1.5">
            <Select
              id="ai-byok"
              value={aiByok}
              onChange={(event) => setAiByok(event.target.value)}
            >
              <SelectItem value="false">BYOK disabled</SelectItem>
              <SelectItem value="true">BYOK enabled</SelectItem>
            </Select>
          </div>
        </FormRow>
      </Section>

      <Section
        title="MCP"
        error={
          toggleMcp.error ??
          createMcpKeyAction.error ??
          revokeMcpKeyAction.error ??
          rotateMcpKeyAction.error
        }
      >
        {mcp ? (
          <p className="text-sm text-muted-foreground">
            {mcp.enabled ? "Enabled" : "Disabled"} · {mcp.keys.length} key(s)
          </p>
        ) : null}
        {mcpConfig ? (
          <p className="text-sm text-muted-foreground">
            Endpoint {mcpConfig.endpoint} · {mcpConfig.authorization}
          </p>
        ) : null}
        <FormRow
          submit="Save MCP"
          pending={toggleMcp.isPending}
          onSubmit={() => toggleMcp.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="mcp-enabled"
              value={mcpEnabled}
              onChange={(event) => setMcpEnabledValue(event.target.value)}
            >
              <SelectItem value="false">Disabled</SelectItem>
              <SelectItem value="true">Enabled</SelectItem>
            </Select>
          </div>
        </FormRow>
        <FormRow
          submit="Create key"
          pending={createMcpKeyAction.isPending}
          onSubmit={() => createMcpKeyAction.mutate(undefined)}
        >
          <Field
            id="mcp-tools"
            label="Allowed tools (comma separated)"
            value={mcpTools}
            onChange={setMcpTools}
          />
        </FormRow>
        {mcpSecret !== "" ? (
          <p className="text-xs break-all text-muted-foreground">{mcpSecret}</p>
        ) : null}
        {rotatedSecret !== "" ? (
          <p className="text-xs break-all text-muted-foreground">
            {rotatedSecret}
          </p>
        ) : null}
        <DataTable
          rows={mcp?.keys ?? []}
          rowKey={(row) => row.key_id}
          columns={[
            { header: "Key", render: (row) => row.key_id },
            { header: "Owner", render: (row) => row.owner_id },
            { header: "Tools", render: (row) => row.tools.join(", ") },
            {
              header: "Status",
              render: (row) => (row.revoked ? "revoked" : "active"),
            },
            {
              header: "",
              render: (row) => (
                <div className="flex gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={rotateMcpKeyAction.isPending || row.revoked}
                    onClick={() => rotateMcpKeyAction.mutate(row.key_id)}
                  >
                    Rotate
                  </Button>
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={revokeMcpKeyAction.isPending || row.revoked}
                    onClick={() => revokeMcpKeyAction.mutate(row.key_id)}
                  >
                    Revoke
                  </Button>
                </div>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Recipes"
        error={recipes.error ?? createRecipeAction.error ?? removeRecipe.error}
      >
        <FormRow
          submit="Create recipe"
          pending={createRecipeAction.isPending}
          onSubmit={() => createRecipeAction.mutate(undefined)}
        >
          <Field
            id="recipe-name"
            label="Name"
            value={recipeName}
            onChange={setRecipeName}
            required
          />
          <Field
            id="recipe-description"
            label="Description"
            value={recipeDescription}
            onChange={setRecipeDescription}
          />
          <Field
            id="recipe-script"
            label="Script"
            value={recipeScript}
            onChange={setRecipeScript}
            required
          />
        </FormRow>
        <DataTable
          rows={recipes.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Description", render: (row) => row.description },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeRecipe.isPending}
                  onClick={() => removeRecipe.mutate(row.id)}
                >
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title="Hooks"
        error={hooks.error ?? registerHookAction.error ?? removeHook.error}
      >
        <FormRow
          submit="Register hook"
          pending={registerHookAction.isPending}
          onSubmit={() => registerHookAction.mutate(undefined)}
        >
          <Field
            id="hook-point"
            label="Point"
            value={hookPoint}
            onChange={setHookPoint}
            required
          />
          <Field
            id="hook-extension"
            label="Extension"
            value={hookExtension}
            onChange={setHookExtension}
            required
          />
          <Field
            id="hook-priority"
            label="Priority"
            type="number"
            value={hookPriority}
            onChange={setHookPriority}
            required
          />
        </FormRow>
        <DataTable
          rows={hooks.data ?? []}
          rowKey={(row, index) => `${row.point}-${row.extension}-${index}`}
          columns={[
            { header: "Point", render: (row) => row.point },
            { header: "Extension", render: (row) => row.extension },
            { header: "Priority", render: (row) => row.priority },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeHook.isPending}
                  onClick={() =>
                    removeHook.mutate({
                      point: row.point,
                      extension: row.extension,
                    })
                  }
                >
                  Unregister
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
