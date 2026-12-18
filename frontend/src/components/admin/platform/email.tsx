import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import {
  createEmailTemplate,
  type EmailTemplateView,
  getEmailSettings,
  saveEmailSettings,
  sendMail,
  testMailTransport,
  updateEmailTemplate,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { fetchArrayPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"

const templatesKey = ["platform", "email-templates"] as const

type TemplateDraft = {
  kind: string
  subject: string
  body: string
}

const emptyDraft: TemplateDraft = {
  kind: "password_reset",
  subject: "",
  body: "",
}

/// Mail settings and email templates.
export function EmailSettings() {
  const queryClient = useQueryClient()
  const emailSettings = useList(["platform", "email-settings"], async () => {
    const { data } = await getEmailSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const invalidate = [
    ["platform", "email-templates"],
    ["platform", "email-settings"],
  ]
  const refresh = () => {
    for (const queryKey of invalidate) {
      void queryClient.invalidateQueries({ queryKey })
    }
  }

  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<TemplateDraft>(emptyDraft)
  const createTemplate = useMutation({
    mutationFn: async () => {
      await createEmailTemplate({
        body: {
          kind: draft.kind,
          subject: draft.subject,
          body: draft.body,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setDraft(emptyDraft)
      refresh()
    },
  })
  const resetTemplate = useMutation({
    mutationFn: async (id: string) => {
      await updateEmailTemplate({
        path: { id },
        body: { subject: "Reset", body: "Reset" },
        throwOnError: true,
      })
    },
    onSuccess: refresh,
  })
  const testTransport = useAction(async () => {
    await testMailTransport({ throwOnError: true })
  }, invalidate)
  const sendTestMail = useAction(async () => {
    await sendMail({
      body: { subject: "Test", body: "Test message", user_id: null },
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

  const templateFailure = createTemplate.error ?? resetTemplate.error

  const columns = useMemo<ColumnDef<DataGridFeatures, EmailTemplateView>[]>(
    () => [
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.kind}</span>
        ),
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "subject",
        header: ({ column }) => (
          <DataGridColumnHeader title="Subject" column={column} visibility />
        ),
        cell: ({ row }) => row.original.subject,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.kind}
            actions={[
              {
                label: "Reset",
                disabled: resetTemplate.isPending,
                onSelect: () => resetTemplate.mutate(row.original.id),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [resetTemplate.isPending, resetTemplate.mutate],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={templateFailure} />

      <ResourceTable
        title="Email templates"
        description="Templates used for outgoing mail."
        columns={columns}
        getRowId={(template) => template.id}
        queryKey={templatesKey}
        query={(request) =>
          fetchArrayPage<EmailTemplateView>(
            "/api/v1/email/templates",
            request,
            (template) => `${template.kind} ${template.subject}`,
          )
        }
        searchPlaceholder="Search templates…"
        actions={
          <Button
            onClick={() => {
              setDraft(emptyDraft)
              setCreating(true)
            }}
          >
            Add template
          </Button>
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add template"
        description="Create an email template."
        submitLabel="Create template"
        pending={createTemplate.isPending}
        error={createTemplate.error}
        onSubmit={() => createTemplate.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="template-kind">Kind</Label>
          <Input
            id="template-kind"
            required
            value={draft.kind}
            onChange={(event) =>
              setDraft({ ...draft, kind: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="template-subject">Subject</Label>
          <Input
            id="template-subject"
            required
            value={draft.subject}
            onChange={(event) =>
              setDraft({ ...draft, subject: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="template-body">Body</Label>
          <Input
            id="template-body"
            required
            value={draft.body}
            onChange={(event) =>
              setDraft({ ...draft, body: event.target.value })
            }
          />
        </div>
      </FormSheet>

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
