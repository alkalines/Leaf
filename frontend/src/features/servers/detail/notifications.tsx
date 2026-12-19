import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import {
  getServerNotificationPreferences,
  updateServerNotificationPreferences,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import {
  PageHeader,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { toApiError } from "@/lib/api"

/// Per-server backup notification preferences for the signed-in user.
export function NotificationsPage({ serverId }: { serverId: string }) {
  const queryClient = useQueryClient()
  const [manual, setManual] = useState(false)
  const [scheduled, setScheduled] = useState(false)

  const preferences = useQuery({
    queryKey: ["server", serverId, "notification-preferences"],
    queryFn: async () => {
      try {
        const { data } = await getServerNotificationPreferences({
          path: { id: serverId },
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
        path: { id: serverId },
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
        ["server", serverId, "notification-preferences"],
        data,
      )
    },
  })

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Notifications"
        description="Backup completion notifications for your account on this server."
      />
      <ErrorAlert error={preferences.error ?? save.error} />
      <SettingsGroup
        title="Backup notifications"
        description="Choose which backup completions notify you."
        actions={
          <Button
            type="button"
            size="sm"
            disabled={save.isPending}
            onClick={() => save.mutate()}
          >
            {save.isPending ? "Saving..." : "Save preferences"}
          </Button>
        }
      >
        <SettingsRow
          title="Manual backup completion notifications"
          description="Notify me when a manual backup finishes."
          htmlFor="notify-manual-backup"
        >
          <Switch
            id="notify-manual-backup"
            checked={manual}
            onCheckedChange={setManual}
          />
        </SettingsRow>
        <SettingsRow
          title="Scheduled backup completion notifications"
          description="Notify me when a scheduled backup finishes."
          htmlFor="notify-scheduled-backup"
        >
          <Switch
            id="notify-scheduled-backup"
            checked={scheduled}
            onCheckedChange={setScheduled}
          />
        </SettingsRow>
      </SettingsGroup>
    </div>
  )
}
