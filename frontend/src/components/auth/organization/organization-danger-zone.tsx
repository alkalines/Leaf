import { useNavigate } from "@tanstack/react-router"
import { useState } from "react"
import { toast } from "sonner"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Separator } from "@/components/ui/separator"
import { useDeleteOrganization } from "@/features/settings/hooks"
import { errorMessage } from "@/lib/api"

export type OrganizationDangerZoneProps = {
  className?: string
  organizationId: string
  organizationSlug: string
}

/// Danger zone with the delete-organization confirmation.
export function OrganizationDangerZone({
  className,
  organizationId,
}: OrganizationDangerZoneProps) {
  const navigate = useNavigate()
  const remove = useDeleteOrganization()
  const [confirmOpen, setConfirmOpen] = useState(false)

  async function confirmDelete() {
    try {
      await remove.mutateAsync(organizationId)
      setConfirmOpen(false)
      toast.success("Organization deleted.")
      await navigate({ to: "/settings/organizations" })
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div className={className}>
      <h2 className="mb-3 text-sm font-semibold text-destructive">
        Danger zone
      </h2>
      <Card>
        <CardContent className="flex items-center justify-between gap-4">
          <div>
            <p className="text-sm font-medium">Delete organization</p>
            <p className="text-sm text-muted-foreground">
              Permanently remove this organization. It must own no servers.
            </p>
          </div>
          <Button
            type="button"
            variant="destructive"
            size="sm"
            disabled={remove.isPending}
            onClick={() => setConfirmOpen(true)}
          >
            Delete organization
          </Button>
        </CardContent>
        <Separator />
      </Card>

      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        title="Delete organization"
        description={
          "This cannot be undone. Servers still owned by the organization must be moved first."
        }
        confirmLabel="Delete"
        pending={remove.isPending}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  )
}
