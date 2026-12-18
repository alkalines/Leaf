import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import type { ServerView } from "@/client"
import {
  getServerNotificationPreferences,
  updateServerNotificationPreferences,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { Section } from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

/// Per-server backup notification preferences for the signed-in user.
export function NotificationsTab({ server }: { server: ServerView }) {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
  const [manual, setManual] = useState(false)
  const [scheduled, setScheduled] = useState(false)

  const preferences = useQuery({
    queryKey: ["server", server.id, "notification-preferences"],
    queryFn: async () => {
      try {
        const { data } = await getServerNotificationPreferences({
          path: { id: server.id },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    if (!preferences.data) {
      return
    }
    setManual(preferences.data.manual_backup)
    setScheduled(preferences.data.scheduled_backup)
  }, [preferences.data])

  const save = useMutation({
    mutationFn: async () => {
      const { data } = await updateServerNotificationPreferences({
        path: { id: server.id },
        body: {
          manual_backup: manual,
          scheduled_backup: scheduled,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(
        ["server", server.id, "notification-preferences"],
        data,
      )
    },
  })

  const failure = preferences.error ?? save.error

  return (
    <Section title={t("servers.notifications.title")} error={failure}>
      <div className="flex flex-col gap-3 text-sm">
        <div className="flex items-center gap-2">
          <Switch
            id="notify-manual-backup"
            checked={manual}
            onCheckedChange={setManual}
          />
          <label htmlFor="notify-manual-backup">
            {t("servers.notifications.manual")}
          </label>
        </div>
        <div className="flex items-center gap-2">
          <Switch
            id="notify-scheduled-backup"
            checked={scheduled}
            onCheckedChange={setScheduled}
          />
          <label htmlFor="notify-scheduled-backup">
            {t("servers.notifications.scheduled")}
          </label>
        </div>
        <div>
          <Button
            type="button"
            disabled={save.isPending}
            onClick={() => save.mutate(undefined)}
          >
            {save.isPending
              ? t("common.savingDots")
              : t("servers.notifications.save")}
          </Button>
        </div>
        {failure ? (
          <p role="alert" className="text-destructive">
            {errorMessage(failure)}
          </p>
        ) : null}
      </div>
    </Section>
  )
}
