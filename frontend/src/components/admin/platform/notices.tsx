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
import { useTranslation } from "@/lib/i18n"

/// User notices shown in the panel.
export function NoticesSettings() {
  const { t } = useTranslation()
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
      title={t("admin.platform.notices")}
      error={notices.error ?? createNoticeAction.error ?? removeNotice.error}
    >
      <FormRow
        submit={t("admin.platform.createNotice")}
        pending={createNoticeAction.isPending}
        onSubmit={() => createNoticeAction.mutate(undefined)}
      >
        <Field
          id="notice-title"
          label={t("admin.platform.noticeTitle")}
          value={noticeTitle}
          onChange={setNoticeTitle}
          required
        />
        <Field
          id="notice-body"
          label={t("admin.platform.noticeBody")}
          value={noticeBody}
          onChange={setNoticeBody}
          required
        />
      </FormRow>
      <DataTable
        rows={notices.data ?? []}
        rowKey={(row) => row.id}
        columns={[
          {
            header: t("admin.platform.noticeTitle"),
            render: (row) => row.title,
          },
          { header: t("admin.platform.noticeBody"), render: (row) => row.body },
          {
            header: t("admin.platform.noticesActive"),
            render: (row) => (
              <Badge variant={row.active ? "default" : "outline"}>
                {row.active ? t("common.yes") : t("common.no")}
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
                {t("common.delete")}
              </Button>
            ),
          },
        ]}
      />
    </Section>
  )
}
