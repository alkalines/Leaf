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
import { useTranslation } from "@/lib/i18n"

/// Administrator API credentials: create, update the memo, and revoke.
export function ApiCredentialsSettings() {
  const { t } = useTranslation()
  const credentials = useList(["platform", "credentials"], async () => {
    const { data } = await listApiCredentials({ throwOnError: true })

    return data?.data ?? []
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
      title={t("admin.platform.credentials")}
      error={
        credentials.error ??
        createCredentialAction.error ??
        revokeCredential.error ??
        updateCredentialMeta.error
      }
    >
      <FormRow
        submit={t("admin.platform.createCredential")}
        pending={createCredentialAction.isPending}
        onSubmit={() => createCredentialAction.mutate(undefined)}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="credential-scope"
            value={credentialScope}
            onChange={setCredentialScope}
            ariaLabel={t("admin.platform.scope")}
          >
            <SelectOption value="end_user">
              {t("admin.platform.endUser")}
            </SelectOption>
            <SelectOption value="admin">
              {t("admin.platform.administrator")}
            </SelectOption>
          </SelectInput>
        </div>
        <Field
          id="credential-memo"
          label={t("admin.platform.memo")}
          value={credentialMemo}
          onChange={setCredentialMemo}
        />
      </FormRow>
      <FormRow
        submit={t("admin.platform.updateMemo")}
        pending={updateCredentialMeta.isPending}
        onSubmit={() => updateCredentialMeta.mutate(undefined)}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="credential-target"
            value={credentialTarget}
            onChange={setCredentialTarget}
            ariaLabel={t("admin.platform.credential")}
          >
            <SelectOption value="">
              {t("admin.platform.pickCredential")}
            </SelectOption>
            {(credentials.data ?? []).map((credential) => (
              <SelectOption key={credential.id} value={credential.id}>
                {credential.key_id}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="credential-target-memo"
          label={t("admin.platform.memo")}
          value={credentialTargetMemo}
          onChange={setCredentialTargetMemo}
        />
      </FormRow>
      <DataTable
        rows={credentials.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          { header: t("common.keyId"), render: (row) => row.key_id },
          { header: t("admin.platform.scope"), render: (row) => row.scope },
          { header: t("admin.platform.memo"), render: (row) => row.memo },
          {
            header: t("common.status"),
            render: (row) => (
              <Badge variant={row.revoked ? "outline" : "default"}>
                {row.revoked
                  ? t("admin.platform.revoked")
                  : t("admin.platform.active")}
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
                {t("common.revoke")}
              </Button>
            ),
          },
        ]}
      />
    </Section>
  )
}
