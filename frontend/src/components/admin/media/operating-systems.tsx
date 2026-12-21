import { useState } from "react"
import { listMediaGroups } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { Button } from "@/components/ui/button"
import { useList } from "@/features/admin/kit"
import { MediaGroupsDialog } from "./groups-dialog"
import { AdminMediaIsosSections } from "./isos"
import { AdminMediaLocalTemplatesSection } from "./templates"

/// Operating Systems: Local templates, ISOs, and the media group dialog.
export function AdminOperatingSystemsScreen() {
  const [groupsOpen, setGroupsOpen] = useState(false)
  const groups = useList(["media", "groups"], async () => {
    const { data } = await listMediaGroups({ throwOnError: true })

    return data?.data ?? []
  })

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Operating Systems"
        description="Local templates, ISOs, and media groups."
        actions={
          <Button
            variant="outline"
            size="sm"
            onClick={() => setGroupsOpen(true)}
          >
            Media groups
          </Button>
        }
      />
      <AdminMediaLocalTemplatesSection groups={groups.data ?? []} />
      <AdminMediaIsosSections groups={groups.data ?? []} />
      <MediaGroupsDialog open={groupsOpen} onOpenChange={setGroupsOpen} />
    </div>
  )
}
