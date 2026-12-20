import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import {
  getPanelSettings,
  type PanelSettingsResponse,
  updatePanelSettings,
  type UpdatePanelSettings,
} from "@/client"
import { useQueryData } from "@/features/admin/kit"

/// The query key the panel runtime settings read and save share.
export const panelSettingsKey = ["admin", "settings"] as const

/// Load the panel runtime settings and hold one editable draft until it is
/// saved. `toDraft` and `toBody` must be stable functions declared at module
/// scope so the draft initializes once per loaded response.
export function usePanelSettingsDraft<T>({
  toDraft,
  toBody,
  savedMessage,
  canUpdate,
}: {
  toDraft: (settings: PanelSettingsResponse) => T
  toBody: (draft: T) => UpdatePanelSettings
  savedMessage: string
  canUpdate: boolean
}) {
  const queryClient = useQueryClient()
  const settings = useQueryData(panelSettingsKey, async () => {
    const { data } = await getPanelSettings({ throwOnError: true })
    return data
  })
  const [draft, setDraft] = useState<T | null>(null)

  useEffect(() => {
    if (settings.data && draft === null) {
      setDraft(toDraft(settings.data))
    }
  }, [settings.data, draft, toDraft])

  const save = useMutation({
    mutationFn: async (input: T) => {
      const { data } = await updatePanelSettings({
        body: toBody(input),
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(panelSettingsKey, data)
      setDraft(null)
      toast.success(savedMessage)
    },
  })

  const locks = settings.data?.locks
  const environmentLocked =
    !canUpdate || Boolean(locks?.read_only) || Boolean(locks?.demo_mode)
  const isLocked = (key: string) =>
    environmentLocked || Boolean(locks?.locked_fields.includes(key))

  return { settings, draft, setDraft, save, environmentLocked, isLocked }
}
