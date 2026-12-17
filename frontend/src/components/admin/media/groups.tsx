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

/// Media groups used for plan visibility.
export function AdminMediaGroupsScreen() {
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
        title="Media Groups"
        description="Templates and ISOs grouped for plan visibility."
      />

      <Section
        title="Groups"
        description="Templates and ISOs grouped for plan visibility."
        error={groups.error ?? createGroup.error ?? removeGroup.error}
      >
        <FormRow
          submit="Add group"
          pending={createGroup.isPending}
          onSubmit={() => createGroup.mutate(undefined)}
        >
          <Field
            id="group-name"
            label="Name"
            value={groupName}
            onChange={setGroupName}
            required
          />
        </FormRow>
        <DataTable
          rows={groups.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: "Name", render: (row) => row.name },
            { header: "Members", render: (row) => row.member_count },
            {
              header: "",
              render: (row) => (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={removeGroup.isPending}
                  onClick={() => removeGroup.mutate(row.id)}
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
