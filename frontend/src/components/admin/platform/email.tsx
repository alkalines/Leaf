import {
  createEmailTemplate,
  getEmailSettings,
  listEmailTemplates,
  saveEmailSettings,
  sendMail,
  testMailTransport,
  updateEmailTemplate,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { useTranslation } from "@/lib/i18n"

/// Mail settings and email templates.
export function EmailSettings() {
  const { t } = useTranslation()
  const templates = useList(["platform", "email-templates"], async () => {
    const { data } = await listEmailTemplates({ throwOnError: true })

    return data?.data ?? []
  })
  const emailSettings = useList(["platform", "email-settings"], async () => {
    const { data } = await getEmailSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const invalidate = [
    ["platform", "email-templates"],
    ["platform", "email-settings"],
  ]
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

  return (
    <div className="flex flex-col gap-4">
      <Section
        title={t("admin.platform.emailTemplates")}
        error={
          templates.error ?? createTemplateAction.error ?? resetTemplate.error
        }
      >
        <FormRow
          submit={t("admin.platform.createTemplate")}
          pending={createTemplateAction.isPending}
          onSubmit={() => createTemplateAction.mutate(undefined)}
        >
          <Field
            id="template-kind"
            label={t("admin.platform.kind")}
            value={templateKind}
            onChange={setTemplateKind}
            required
          />
          <Field
            id="template-subject"
            label={t("admin.platform.subject")}
            value={templateSubject}
            onChange={setTemplateSubject}
            required
          />
          <Field
            id="template-body"
            label={t("admin.platform.body")}
            value={templateBody}
            onChange={setTemplateBody}
            required
          />
        </FormRow>
        <DataTable
          rows={templates.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("admin.platform.kind"), render: (row) => row.kind },
            {
              header: t("admin.platform.subject"),
              render: (row) => row.subject,
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={resetTemplate.isPending}
                  onClick={() => resetTemplate.mutate(row.id)}
                >
                  {t("admin.platform.reset")}
                </Button>
              ),
            },
          ]}
        />
      </Section>

      <Section
        title={t("admin.platform.mailSettings")}
        error={saveMail.error ?? testTransport.error ?? sendTestMail.error}
      >
        {email ? (
          <p className="text-sm text-muted-foreground">
            {t("admin.platform.currentSender", {
              address: email.from_address,
              transport: email.transport,
            })}
          </p>
        ) : null}
        <FormRow
          submit={t("admin.platform.saveMail")}
          pending={saveMail.isPending}
          onSubmit={() => saveMail.mutate(undefined)}
        >
          <Field
            id="mail-from"
            label={t("admin.platform.fromAddress")}
            value={mailFrom}
            onChange={setMailFrom}
            required
          />
          <Field
            id="mail-transport"
            label={t("admin.platform.transport")}
            value={mailTransport}
            onChange={setMailTransport}
            required
          />
          <Field
            id="mail-host"
            label={t("common.host")}
            value={mailHost}
            onChange={setMailHost}
          />
          <Field
            id="mail-port"
            label={t("common.port")}
            type="number"
            value={mailPort}
            onChange={setMailPort}
          />
          <Field
            id="mail-username"
            label={t("common.username")}
            value={mailUsername}
            onChange={setMailUsername}
          />
          <Field
            id="mail-password"
            label={t("common.password")}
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
            {t("admin.platform.testTransport")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            disabled={sendTestMail.isPending}
            onClick={() => sendTestMail.mutate(undefined)}
          >
            {t("admin.platform.sendTestMail")}
          </Button>
        </div>
      </Section>
    </div>
  )
}
