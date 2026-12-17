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

/// Mail settings and email templates.
export function EmailSettings() {
  const templates = useList(["platform", "email-templates"], async () => {
    const { data } = await listEmailTemplates({ throwOnError: true })

    return data ?? []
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
    </div>
  )
}
