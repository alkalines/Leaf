import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Ban, Pencil, Plus } from "lucide-react"
import { useMemo, useState } from "react"
import {
  type CredentialView,
  createApiCredential,
  revokeApiCredential,
  updateApiCredential,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"

const credentialsKey = ["platform", "credentials"] as const

type CredentialDraft = {
  scope: string
  memo: string
}

const emptyDraft: CredentialDraft = {
  scope: "end_user",
  memo: "",
}

/// Administrator API credentials: create, update the memo, and revoke.
export function ApiCredentialsSettings() {
  const queryClient = useQueryClient()
  const {
    open: creating,
    setOpen: setCreating,
    draft,
    setDraft,
    openSheet,
    closeSheet,
  } = useDraftSheet(emptyDraft)
  const [editing, setEditing] = useState<CredentialView | null>(null)
  const [editMemo, setEditMemo] = useState("")
  const [revoking, setRevoking] = useState<CredentialView | null>(null)

  const create = useMutation({
    mutationFn: async () => {
      await createApiCredential({
        body: {
          scope: draft.scope,
          memo: draft.memo,
          logging: false,
          allowed_ips: [],
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      closeSheet()
      void queryClient.invalidateQueries({ queryKey: credentialsKey })
    },
  })

  const updateMemo = useMutation({
    mutationFn: async (input: { id: string; memo: string }) => {
      await updateApiCredential({
        path: { id: input.id },
        body: { memo: input.memo },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setEditing(null)
      void queryClient.invalidateQueries({ queryKey: credentialsKey })
    },
  })

  const revoke = useMutation({
    mutationFn: async (id: string) => {
      await revokeApiCredential({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setRevoking(null)
      void queryClient.invalidateQueries({ queryKey: credentialsKey })
    },
  })

  const failure = create.error ?? updateMemo.error ?? revoke.error

  const columns = useMemo<ColumnDef<DataGridFeatures, CredentialView>[]>(
    () =>
      tableColumns<CredentialView>([
        {
          id: "key_id",
          accessorKey: "key_id",
          title: "Key id",
          cell: (row) => <span className="font-medium">{row.key_id}</span>,
          primary: true,
          sorting: true,
          minSize: 220,
        },
        {
          id: "scope",
          title: "Scope",
          cell: (row) => row.scope,
        },
        {
          id: "memo",
          title: "Memo",
          cell: (row) => row.memo,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => (
            <StatusBadge tone={activeStatusTone(!row.revoked)}>
              {row.revoked ? "revoked" : "active"}
            </StatusBadge>
          ),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="API credentials"
        description="Credential pairs used to call the panel API."
        columns={columns}
        getRowId={(credential) => credential.id}
        getRowLabel={(credential) => credential.key_id}
        queryKey={credentialsKey}
        query={(request) =>
          fetchPage<CredentialView>("/api/v1/api-credentials", request)
        }
        searchPlaceholder="Search credentials…"
        filters={[
          { key: "key_id", label: "Key id", type: "text" },
          { key: "scope", label: "Scope", type: "text" },
          { key: "memo", label: "Memo", type: "text" },
          { key: "revoked", label: "Status", type: "text" },
        ]}
        rowActions={(credential) => {
          const actions: RowAction[] = [
            {
              label: "Edit memo",
              icon: Pencil,
              onSelect: () => {
                setEditing(credential)
                setEditMemo(credential.memo)
              },
            },
            {
              label: "Revoke",
              icon: Ban,
              destructive: true,
              disabled: revoke.isPending,
              onSelect: () => setRevoking(credential),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add credential",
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
        title="Add credential"
        description="Create an API credential pair."
        submitLabel="Create credential"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
      >
        <Field id="credential-scope" label="Scope">
          <SelectInput
            id="credential-scope"
            value={draft.scope}
            onChange={(value) => setDraft({ ...draft, scope: value })}
            ariaLabel="Scope"
          >
            <SelectOption value="end_user">End user</SelectOption>
            <SelectOption value="admin">Administrator</SelectOption>
          </SelectInput>
        </Field>
        <Field
          id="credential-memo"
          label="Memo"
          value={draft.memo}
          onChange={(value) => setDraft({ ...draft, memo: value })}
        />
      </FormSheet>

      <FormSheet
        open={editing !== null}
        onOpenChange={(open) => {
          if (!open) setEditing(null)
        }}
        title="Edit credential memo"
        description={`Update the memo for ${editing?.key_id ?? "this credential"}.`}
        submitLabel="Update memo"
        pending={updateMemo.isPending}
        error={updateMemo.error}
        onSubmit={() => {
          if (editing) {
            updateMemo.mutate({ id: editing.id, memo: editMemo })
          }
        }}
      >
        <Field id="credential-target-memo" label="Memo">
          <Input
            id="credential-target-memo"
            value={editMemo}
            onChange={(event) => setEditMemo(event.target.value)}
          />
        </Field>
      </FormSheet>

      <ConfirmDialog
        open={revoking !== null}
        onOpenChange={(open) => !open && setRevoking(null)}
        title="Revoke credential"
        description={
          <>Revoke {revoking?.key_id}? Calls using it will stop working.</>
        }
        confirmLabel="Revoke"
        pending={revoke.isPending}
        onConfirm={() => {
          if (revoking) revoke.mutate(revoking.id)
        }}
      />
    </div>
  )
}
