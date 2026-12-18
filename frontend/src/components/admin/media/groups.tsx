import { createMediaGroup, deleteMediaGroup, listMediaGroups } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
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
import { useTranslation } from "@/lib/i18n"

/// Media groups used for plan visibility.
export function AdminMediaGroupsScreen() {
  const { t } = useTranslation()
  const groups = useList(["media", "groups"], async () => {
    const { data } = await listMediaGroups({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [["media", "groups"]]
  const removeGroup = useAction(
    (id: string) => deleteMediaGroup({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [groupName, setGroupName] = useText()
  const createGroup = useAction(async () => {
    await createMediaGroup({
      body: { name: groupName },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title={t("admin.media.groupsTitle")}
        description={t("admin.media.groupsDesc")}
      />

      <Section
        title={t("admin.media.groups")}
        description={t("admin.media.groupsDesc")}
        error={groups.error ?? createGroup.error ?? removeGroup.error}
      >
        <FormRow
          submit={t("admin.media.addGroup")}
          pending={createGroup.isPending}
          onSubmit={() => createGroup.mutate(undefined)}
        >
          <Field
            id="group-name"
            label={t("common.name")}
            value={groupName}
            onChange={setGroupName}
            required
          />
        </FormRow>
        <DataTable
          rows={groups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            { header: t("common.members"), render: (row) => row.member_count },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeGroup.isPending}
                  onClick={() => removeGroup.mutate(row.id)}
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
