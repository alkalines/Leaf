import { listAccountActivity } from "@/client"
import { PageHeader } from "@/components/interface/primitives"
import { DataTable, Section, useList } from "@/features/admin/kit"

/// The signed-in account's own activity feed.
export function AccountActivity() {
  const activity = useList(["account", "activity"], async () => {
    const { data } = await listAccountActivity({ throwOnError: true })

    return data ?? []
  })

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Activity"
        description="Actions recorded for your account and servers."
      />
      <Section title="Recent activity" error={activity.error}>
        <DataTable
          rows={activity.data ?? []}
          rowKey={(row) => row.id}
          empty="No activity yet."
          columns={[
            { header: "When", render: (row) => row.at },
            { header: "Event", render: (row) => row.event },
            {
              header: "Description",
              render: (row) => row.description ?? "",
            },
            {
              header: "Subjects",
              render: (row) =>
                row.subjects
                  .map((subject) => `${subject.kind}:${subject.id}`)
                  .join(", "),
            },
          ]}
        />
      </Section>
    </div>
  )
}
