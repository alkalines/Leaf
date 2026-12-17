import { useState } from "react"
import {
  createApiCredential,
  listApiCredentials,
  revokeApiCredential,
  updateApiCredential,
} from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

/// Administrator API credentials: create, update the memo, and revoke.
export function ApiCredentialsSettings() {
  const credentials = useList(["platform", "credentials"], async () => {
    const { data } = await listApiCredentials({ throwOnError: true })

    return data ?? []
  })
  const invalidate = [["platform", "credentials"]]
  const revokeCredential = useAction(
    (id: string) => revokeApiCredential({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [credentialTarget, setCredentialTarget] = useState("")
  const [credentialTargetMemo, setCredentialTargetMemo] = useText()
  const updateCredentialMeta = useAction(async () => {
    await updateApiCredential({
      path: { id: credentialTarget },
      body: { memo: credentialTargetMemo },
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

  return (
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
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="credential-scope"
            value={credentialScope}
            onChange={setCredentialScope}
            ariaLabel="Scope"
          >
            <SelectOption value="end_user">End user</SelectOption>
            <SelectOption value="admin">Administrator</SelectOption>
          </SelectInput>
        </div>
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
          <SelectInput
            id="credential-target"
            value={credentialTarget}
            onChange={setCredentialTarget}
            ariaLabel="Credential"
          >
            <SelectOption value="">Pick a credential</SelectOption>
            {(credentials.data ?? []).map((credential) => (
              <SelectOption key={credential.id} value={credential.id}>
                {credential.key_id}
              </SelectOption>
            ))}
          </SelectInput>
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
              <Badge variant={row.revoked ? "outline" : "default"}>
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
  )
}
