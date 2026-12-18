import { cn } from "cn"
import { ShieldCheck } from "lucide-react"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Skeleton } from "@/components/ui/skeleton"
import { useSession } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { DisableTwoFactorDialog } from "./disable-two-factor-dialog"
import { EnableTwoFactorDialog } from "./enable-two-factor-dialog"
import { RegenerateBackupCodesDialog } from "./regenerate-backup-codes-dialog"

export type TwoFactorSettingsProps = {
  className?: string
}

/// Security-settings card for enrolling in and managing two-factor auth.
export function TwoFactorSettings({ className }: TwoFactorSettingsProps) {
  const { t } = useTranslation()
  const session = useSession()
  const isEnabled = session.data?.two_factor_active ?? false
  const [enableOpen, setEnableOpen] = useState(false)
  const [disableOpen, setDisableOpen] = useState(false)
  const [regenerateOpen, setRegenerateOpen] = useState(false)

  return (
    <div className={cn("flex flex-col gap-3", className)}>
      <div className="flex items-end justify-between gap-3">
        <h2 className="truncate text-sm font-semibold">
          {t("auth.twoFactor.title")}
        </h2>
        {!session.isPending && (
          <span className="text-xs text-muted-foreground">
            {isEnabled
              ? t("auth.twoFactor.enabled")
              : t("auth.twoFactor.disabled")}
          </span>
        )}
      </div>

      <Card>
        <CardContent>
          {session.isPending ? (
            <Skeleton className="h-24 w-full" />
          ) : isEnabled ? (
            <div className="flex flex-col gap-3">
              <p className="text-sm text-muted-foreground">
                {t("auth.twoFactor.activeDesc")}
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => setRegenerateOpen(true)}
                >
                  {t("auth.twoFactor.regenerate")}
                </Button>
                <Button
                  type="button"
                  variant="destructive"
                  size="sm"
                  onClick={() => setDisableOpen(true)}
                >
                  {t("auth.twoFactor.disable")}
                </Button>
              </div>
            </div>
          ) : (
            <Empty>
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <ShieldCheck />
                </EmptyMedia>
                <EmptyTitle>{t("auth.twoFactor.protect")}</EmptyTitle>
                <EmptyDescription>
                  {t("auth.twoFactor.protectDesc")}
                </EmptyDescription>
              </EmptyHeader>
              <EmptyContent>
                <Button
                  type="button"
                  size="sm"
                  onClick={() => setEnableOpen(true)}
                >
                  {t("auth.twoFactor.enable")}
                </Button>
              </EmptyContent>
            </Empty>
          )}
        </CardContent>
      </Card>

      <EnableTwoFactorDialog open={enableOpen} onOpenChange={setEnableOpen} />
      <DisableTwoFactorDialog
        open={disableOpen}
        onOpenChange={setDisableOpen}
      />
      <RegenerateBackupCodesDialog
        open={regenerateOpen}
        onOpenChange={setRegenerateOpen}
      />
    </div>
  )
}
