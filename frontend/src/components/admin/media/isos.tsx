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

/// Installable ISO images.
export function AdminMediaIsosScreen() {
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
        title="ISOs"
        description="Installable ISO images available to virtual machines."
      />

      <Section
        title="ISO images"
        error={isos.error ?? createIsoAction.error ?? removeIso.error}
      >
        <FormRow
          submit="Add ISO"
          pending={createIsoAction.isPending}
          onSubmit={() => createIsoAction.mutate(undefined)}
        >
          <Field
            id="iso-name"
            label="Name"
            value={isoName}
            onChange={setIsoName}
            required
          />
          <Field
            id="iso-distribution"
            label="Distribution"
            value={isoDist}
            onChange={setIsoDist}
            required
          />
          <Field
            id="iso-architecture"
            label="Architecture"
            value={isoArch}
            onChange={setIsoArch}
            required
          />
          <Field
            id="iso-source"
            label="Source"
            value={isoSource}
            onChange={setIsoSource}
            required
          />
        </FormRow>
        <DataTable
          rows={isos.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Distribution", render: (row) => row.distribution },
            { header: "Architecture", render: (row) => row.architecture },
            {
              header: "Status",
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
                  Delete
                </Button>
              ),
            },
          ]}
        />
      </Section>
    </div>
  )
}
