import { useState } from "react"
import { createNotice, deleteNotice, listNotices, listUsers } from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Label } from "@/components/ui/label"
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
import { keys } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

/// User notices shown in the panel.
export function NoticesSettings() {
  const { t } = useTranslation()
  const notices = useList(["platform", "notices"], async () => {
    const { data } = await listNotices({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [["platform", "notices"]]
  const removeNotice = useAction(
    (id: string) => deleteNotice({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const [noticeTitle, setNoticeTitle] = useText()
  const [noticeBody, setNoticeBody] = useText()
  const [audience, setAudience] = useText("all")
  const [selectedUsers, setSelectedUsers] = useState<string[]>([])
  const users = useList(
    keys.users,
    async () => {
      const { data } = await listUsers({ throwOnError: true })

      return data?.data ?? []
    },
    audience === "users",
  )
  const toggleUser = (id: string) => {
    setSelectedUsers((current) =>
      current.includes(id)
        ? current.filter((userId) => userId !== id)
        : [...current, id],
    )
  }
  const createNoticeAction = useAction(async () => {
    await createNotice({
      body: {
        title: noticeTitle,
        body: noticeBody,
        audience,
        users: audience === "users" ? selectedUsers : [],
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <Section
      title={t("admin.platform.notices")}
      error={
        notices.error ??
        users.error ??
        createNoticeAction.error ??
        removeNotice.error
      }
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
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="notice-audience">
            {t("admin.platform.noticeAudience")}
          </Label>
          <SelectInput
            id="notice-audience"
            value={audience}
            onChange={setAudience}
            className="w-48"
          >
            <SelectOption value="all">
              {t("admin.platform.audienceAll")}
            </SelectOption>
            <SelectOption value="admins">
              {t("admin.platform.audienceAdmins")}
            </SelectOption>
            <SelectOption value="users">
              {t("admin.platform.audienceUsers")}
            </SelectOption>
          </SelectInput>
        </div>
        {audience === "users" ? (
          <div className="flex w-full flex-col gap-1.5">
            <Label>{t("admin.platform.noticeUsers")}</Label>
            <div className="max-h-40 overflow-y-auto rounded-lg border p-2">
              {(users.data ?? []).map((user) => (
                <label
                  key={user.id}
                  htmlFor={`notice-user-${user.id}`}
                  className="flex items-center gap-2 text-sm"
                >
                  <Checkbox
                    id={`notice-user-${user.id}`}
                    checked={selectedUsers.includes(user.id)}
                    onCheckedChange={() => toggleUser(user.id)}
                  />
                  {user.email}
                </label>
              ))}
            </div>
          </div>
        ) : null}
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
