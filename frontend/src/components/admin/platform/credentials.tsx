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
import { ErrorAlert } from "@/components/admin/common"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchArrayPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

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
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<CredentialDraft>(emptyDraft)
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
      setCreating(false)
      setDraft(emptyDraft)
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
    () => [
      {
        accessorKey: "key_id",
        id: "key_id",
        header: ({ column }) => (
          <DataGridColumnHeader title="Key id" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.key_id}</span>
        ),
        minSize: 220,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "scope",
        header: ({ column }) => (
          <DataGridColumnHeader title="Scope" column={column} visibility />
        ),
        cell: ({ row }) => row.original.scope,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "memo",
        header: ({ column }) => (
          <DataGridColumnHeader title="Memo" column={column} visibility />
        ),
        cell: ({ row }) => row.original.memo,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={row.original.revoked ? "outline" : "default"}>
            {row.original.revoked ? "revoked" : "active"}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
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
          fetchArrayPage<CredentialView>(
            "/api/v1/api-credentials",
            request,
            (credential) =>
              `${credential.memo} ${credential.key_id} ${credential.owner_id}`,
          )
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
              setDraft(emptyDraft)
              setCreating(true)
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="credential-scope">Scope</Label>
          <SelectInput
            id="credential-scope"
            value={draft.scope}
            onChange={(value) => setDraft({ ...draft, scope: value })}
            ariaLabel="Scope"
          >
            <SelectOption value="end_user">End user</SelectOption>
            <SelectOption value="admin">Administrator</SelectOption>
          </SelectInput>
        </div>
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="credential-target-memo">Memo</Label>
          <Input
            id="credential-target-memo"
            value={editMemo}
            onChange={(event) => setEditMemo(event.target.value)}
          />
        </div>
      </FormSheet>

      <AlertDialog
        open={revoking !== null}
        onOpenChange={(open) => !open && setRevoking(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Revoke credential</AlertDialogTitle>
            <AlertDialogDescription>
              Revoke {revoking?.key_id}? Calls using it will stop working.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={revoke.isPending}
              onClick={() => {
                if (revoking) revoke.mutate(revoking.id)
              }}
            >
              Revoke
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
