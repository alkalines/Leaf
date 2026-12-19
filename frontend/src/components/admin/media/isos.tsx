import { useState } from "react"
import { createIso, deleteIso, listIsos } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
} from "@/features/admin/kit"
import { useTranslation } from "@/lib/i18n"

/// Installable ISO images.
export function AdminMediaIsosScreen() {
  const { t } = useTranslation()
  const isos = useList(["media", "isos"], async () => {
    const { data } = await listIsos({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [["media", "isos"]]
  const removeIso = useAction(
    (id: string) => deleteIso({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [isoName, setIsoName] = useState("")
  const [isoDist, setIsoDist] = useState("")
  const [isoArch, setIsoArch] = useState("x86_64")
  const [isoSource, setIsoSource] = useState("")

  const createIsoAction = useAction(async () => {
    await createIso({
      body: {
        name: isoName,
        distribution: isoDist,
        architecture: isoArch,
        source: isoSource,
        source_kind: "url",
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title={t("admin.media.isosTitle")}
        description={t("admin.media.isosDesc")}
      />

      <Section
        title={t("admin.media.isoImages")}
        error={isos.error ?? createIsoAction.error ?? removeIso.error}
      >
        <FormRow
          submit={t("admin.media.addIso")}
          pending={createIsoAction.isPending}
          onSubmit={() => createIsoAction.mutate(undefined)}
        >
          <Field
            id="iso-name"
            label={t("common.name")}
            value={isoName}
            onChange={setIsoName}
            required
          />
          <Field
            id="iso-distribution"
            label={t("common.distribution")}
            value={isoDist}
            onChange={setIsoDist}
            required
          />
          <Field
            id="iso-architecture"
            label={t("common.architecture")}
            value={isoArch}
            onChange={setIsoArch}
            required
          />
          <Field
            id="iso-source"
            label={t("common.source")}
            value={isoSource}
            onChange={setIsoSource}
            required
          />
        </FormRow>
        <DataTable
          rows={isos.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("common.distribution"),
              render: (row) => row.distribution,
            },
            {
              header: t("common.architecture"),
              render: (row) => row.architecture,
            },
            {
              header: t("common.status"),
              render: (row) => <Badge variant="outline">{row.status}</Badge>,
            },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeIso.isPending}
                  onClick={() => removeIso.mutate(row.id)}
                >
                  {t("common.delete")}
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
