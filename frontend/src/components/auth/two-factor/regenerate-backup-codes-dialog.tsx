import { KeyRound } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"

import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogMedia,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  errorMessage,
  useRegenerateRecoveryCodes,
} from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { BackupCodes } from "./backup-codes"

export type RegenerateBackupCodesDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
}

/// Replace the recovery codes with a fresh set, shown once.
export function RegenerateBackupCodesDialog({
  open,
  onOpenChange,
}: RegenerateBackupCodesDialogProps) {
  const { t } = useTranslation()
  const regenerate = useRegenerateRecoveryCodes()
  const [code, setCode] = useState("")
  const [codes, setCodes] = useState<string[]>([])

  function handleOpenChange(next: boolean) {
    if (!next) {
      setCode("")
      setCodes([])
    }
    onOpenChange(next)
  }

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      const data = await regenerate.mutateAsync(code.trim())
      setCodes(data.recovery_codes)
      setCode("")
      toast.success(t("auth.twoFactor.regenerated"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <AlertDialog open={open} onOpenChange={handleOpenChange}>
      <AlertDialogContent>
        {codes.length > 0 ? (
          <div className="flex flex-col gap-4">
            <AlertDialogHeader>
              <AlertDialogMedia>
                <KeyRound />
              </AlertDialogMedia>
              <AlertDialogTitle>
                {t("auth.twoFactor.newCodes")}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {t("auth.twoFactor.newCodesDesc")}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <BackupCodes codes={codes} />
            <AlertDialogFooter>
              <Button type="button" onClick={() => handleOpenChange(false)}>
                {t("common.done")}
              </Button>
            </AlertDialogFooter>
          </div>
        ) : (
          <form onSubmit={submit} className="flex flex-col gap-4">
            <AlertDialogHeader>
              <AlertDialogMedia>
                <KeyRound />
              </AlertDialogMedia>
              <AlertDialogTitle>
                {t("auth.twoFactor.regenerateTitle")}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {t("auth.twoFactor.regenerateDesc")}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <Field>
              <FieldLabel htmlFor="regenerate-two-factor-code">
                {t("auth.twoFactor.authCode")}
              </FieldLabel>
              <Input
                id="regenerate-two-factor-code"
                inputMode="numeric"
                autoComplete="one-time-code"
                value={code}
                disabled={regenerate.isPending}
                onChange={(event) => setCode(event.target.value)}
                required
              />
            </Field>
            <AlertDialogFooter>
              <AlertDialogCancel asChild>
                <Button type="button" variant="outline">
                  {t("common.cancel")}
                </Button>
              </AlertDialogCancel>
              <Button type="submit" disabled={regenerate.isPending}>
                {t("auth.twoFactor.regenerateSubmit")}
              </Button>
            </AlertDialogFooter>
          </form>
        )}
      </AlertDialogContent>
    </AlertDialog>
  )
}
