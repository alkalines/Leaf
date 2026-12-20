import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, RotateCcw } from "lucide-react"
import { useMemo } from "react"
import {
  createEmailTemplate,
  type EmailTemplateView,
  updateEmailTemplate,
} from "@/client"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"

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

/// Email templates used for outgoing mail.
export function EmailTemplatesSettings() {
  const queryClient = useQueryClient()
  const {
    open: creating,
    setOpen: setCreating,
    draft,
    setDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyDraft)
  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: templatesKey })
  }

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
      closeSheet()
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

  const templateFailure = createTemplate.error ?? resetTemplate.error

  const columns = useMemo<ColumnDef<DataGridFeatures, EmailTemplateView>[]>(
    () =>
      tableColumns<EmailTemplateView>([
        {
          id: "kind",
          accessorKey: "kind",
          title: "Kind",
          cell: (row) => <span className="font-medium">{row.kind}</span>,
          primary: true,
          sorting: true,
          minSize: 160,
        },
        {
          id: "subject",
          title: "Subject",
          cell: (row) => row.subject,
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={templateFailure} />

      <ResourceTable
        title="Email templates"
        description="Templates used for outgoing mail."
        columns={columns}
        getRowId={(template) => template.id}
        getRowLabel={(template) => template.kind}
        queryKey={templatesKey}
        query={(request) =>
          fetchPage<EmailTemplateView>("/api/v1/email/templates", request)
        }
        searchPlaceholder="Search templates…"
        rowActions={(template) => {
          const actions: RowAction[] = [
            {
              label: "Reset",
              icon: RotateCcw,
              disabled: resetTemplate.isPending,
              onSelect: () => resetTemplate.mutate(template.id),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add template",
            icon: Plus,
            onClick: () => {
              openSheet()
            },
          },
        ]}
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
        <Field id="template-kind" label="Kind">
          <Input
            id="template-kind"
            required
            value={draft.kind}
            onChange={(event) =>
              setDraft({ ...draft, kind: event.target.value })
            }
          />
        </Field>
        <Field id="template-subject" label="Subject">
          <Input
            id="template-subject"
            required
            value={draft.subject}
            onChange={(event) =>
              setDraft({ ...draft, subject: event.target.value })
            }
          />
        </Field>
        <Field id="template-body" label="Body">
          <Input
            id="template-body"
            required
            value={draft.body}
            onChange={(event) =>
              setDraft({ ...draft, body: event.target.value })
            }
          />
        </Field>
      </FormSheet>
    </div>
  )
}
