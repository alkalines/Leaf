import { createNotice, deleteNotice, listNotices } from "@/client"
import { Badge } from "@/components/ui/badge"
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

/// User notices shown in the panel.
export function NoticesSettings() {
  const notices = useList(["platform", "notices"], async () => {
    const { data } = await listNotices({ throwOnError: true })

    return data ?? []
  })
  const invalidate = [["platform", "notices"]]
  const removeNotice = useAction(
    (id: string) => deleteNotice({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [noticeTitle, setNoticeTitle] = useText()
  const [noticeBody, setNoticeBody] = useText()
  const createNoticeAction = useAction(async () => {
    await createNotice({
      body: { title: noticeTitle, body: noticeBody, audience: "all" },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <Section
      title="Notices"
      error={notices.error ?? createNoticeAction.error ?? removeNotice.error}
    >
      <FormRow
        submit="Create notice"
        pending={createNoticeAction.isPending}
        onSubmit={() => createNoticeAction.mutate(undefined)}
      >
        <Field
          id="notice-title"
          label="Title"
          value={noticeTitle}
          onChange={setNoticeTitle}
          required
        />
        <Field
          id="notice-body"
          label="Body"
          value={noticeBody}
          onChange={setNoticeBody}
          required
        />
      </FormRow>
      <DataTable
        rows={notices.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          { header: "Title", render: (row) => row.title },
          { header: "Body", render: (row) => row.body },
          {
            header: "Active",
            render: (row) => (
              <Badge variant={row.active ? "default" : "outline"}>
                {row.active ? "yes" : "no"}
              </Badge>
            ),
          },
          {
            header: "",
            render: (row) => (
              <Button
                variant="destructive"
                size="sm"
                disabled={removeNotice.isPending}
                onClick={() => removeNotice.mutate(row.id)}
              >
                Delete
              </Button>
            ),
          },
        ]}
      />
    </Section>
  )
}
