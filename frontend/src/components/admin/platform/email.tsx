import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, RotateCcw } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createEmailTemplate,
  type EmailTemplateView,
  updateEmailTemplate,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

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
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<TemplateDraft>(emptyDraft)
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
    ],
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
              setDraft(emptyDraft)
              setCreating(true)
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
    </div>
  )
}
