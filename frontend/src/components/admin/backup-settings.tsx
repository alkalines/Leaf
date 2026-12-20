import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { getBackupSettings, saveBackupSettings } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import {
  ErrorAlert,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { useQueryData } from "@/features/admin/kit"
import { useSession } from "@/features/sessions/hooks"

import { hasPermission } from "./permissions"

/// Backup host selection, throttling, and pruning settings.
export function AdminBackupSettingsScreen() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "backup update") : false
  const [pruneAge, setPruneAge] = useState("0")
  const [randomHost, setRandomHost] = useState(false)
  const [throttleLimit, setThrottleLimit] = useState("0")
  const [throttlePeriod, setThrottlePeriod] = useState("0")

  const settings = useQueryData(["backups", "settings"], async () => {
    const { data } = await getBackupSettings({ throwOnError: true })
    return data
  })

  useEffect(() => {
    if (!settings.data) {
      return
    }
    setPruneAge(String(settings.data.prune_age_seconds))
    setRandomHost(settings.data.random_host_selection)
    setThrottleLimit(String(settings.data.throttle?.limit ?? 0))
    setThrottlePeriod(String(settings.data.throttle?.period_seconds ?? 0))
  }, [settings.data])

  const save = useMutation({
    mutationFn: async () => {
      const { data } = await saveBackupSettings({
        body: {
          prune_age_seconds: Number(pruneAge),
          random_host_selection: randomHost,
          throttle_limit: Number(throttleLimit),
          throttle_period_seconds: Number(throttlePeriod),
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["backups", "settings"], data)
      toast.success("Backup settings saved.")
    },
  })

  const failure = settings.error ?? save.error

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Backup Settings"
        description="Host selection, throttling, and pruning."
      />
      <ErrorAlert error={failure} />
      <SettingsGroup
        title="Selection and pruning"
        description="How backups pick hosts and expire in-progress runs."
      >
        <SettingsRow
          title="Prune age"
          description="Seconds an in-progress backup may run before it is marked failed."
          htmlFor="backup-prune-age"
        >
          <Input
            id="backup-prune-age"
            type="number"
            className="w-32"
            value={pruneAge}
            disabled={!canUpdate}
            onChange={(event) => setPruneAge(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Random host selection"
          description="Allow a node without an associated host to use a global host."
          htmlFor="backup-random-host"
        >
          <Switch
            id="backup-random-host"
            checked={randomHost}
            disabled={!canUpdate}
            onCheckedChange={setRandomHost}
          />
        </SettingsRow>
        <SettingsRow
          title="Throttle limit"
          description="Backup creations allowed in the period; zero disables the throttle."
          htmlFor="backup-throttle-limit"
        >
          <Input
            id="backup-throttle-limit"
            type="number"
            className="w-32"
            value={throttleLimit}
            disabled={!canUpdate}
            onChange={(event) => setThrottleLimit(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Throttle period"
          description="Throttle window in seconds."
          htmlFor="backup-throttle-period"
        >
          <Input
            id="backup-throttle-period"
            type="number"
            className="w-32"
            value={throttlePeriod}
            disabled={!canUpdate}
            onChange={(event) => setThrottlePeriod(event.target.value)}
          />
        </SettingsRow>
      </SettingsGroup>
      <div className="flex justify-end">
        <Button
          type="button"
          disabled={!canUpdate || save.isPending}
          onClick={() => save.mutate(undefined)}
        >
          {save.isPending ? "Saving..." : "Save backup settings"}
        </Button>
      </div>
    </div>
  )
}
