import { useNavigate } from "@tanstack/react-router"
import { useState } from "react"
import { toast } from "sonner"

import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Separator } from "@/components/ui/separator"
import { errorMessage } from "@/features/sessions/hooks"
import { useDeleteOrganization } from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"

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
  const { t } = useTranslation()
  const navigate = useNavigate()
  const remove = useDeleteOrganization()
  const [confirmOpen, setConfirmOpen] = useState(false)

  async function confirmDelete() {
    try {
      await remove.mutateAsync(organizationId)
      setConfirmOpen(false)
      toast.success(t("auth.organization.deleted"))
      await navigate({ to: "/settings/organizations" })
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div className={className}>
      <h2 className="mb-3 text-sm font-semibold text-destructive">
        {t("auth.organization.dangerZone")}
      </h2>
      <Card>
        <CardContent className="flex items-center justify-between gap-4">
          <div>
            <p className="text-sm font-medium">
              {t("auth.organization.delete")}
            </p>
            <p className="text-sm text-muted-foreground">
              {t("auth.organization.deleteDesc")}
            </p>
          </div>
          <Button
            type="button"
            variant="destructive"
            size="sm"
            disabled={remove.isPending}
            onClick={() => setConfirmOpen(true)}
          >
            {t("auth.organization.delete")}
          </Button>
        </CardContent>
        <Separator />
      </Card>

      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("auth.organization.delete")}</AlertDialogTitle>
            <AlertDialogDescription>
              {t("auth.organization.deleteConfirm")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel asChild>
              <Button type="button" variant="outline">
                {t("common.cancel")}
              </Button>
            </AlertDialogCancel>
            <Button
              type="button"
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => void confirmDelete()}
            >
              {t("common.delete")}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
