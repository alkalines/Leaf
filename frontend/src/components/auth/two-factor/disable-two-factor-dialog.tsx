import { ShieldAlert } from "lucide-react"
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
import { errorMessage, useDisableTwoFactor } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export type DisableTwoFactorDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
}

/// Confirm turning two-factor off with a valid code.
export function DisableTwoFactorDialog({
  open,
  onOpenChange,
}: DisableTwoFactorDialogProps) {
  const { t } = useTranslation()
  const disable = useDisableTwoFactor()
  const [code, setCode] = useState("")

  function handleOpenChange(next: boolean) {
    if (!next) setCode("")
    onOpenChange(next)
  }

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await disable.mutateAsync(code.trim())
      setCode("")
      toast.success(t("auth.twoFactor.disabledToast"))
      handleOpenChange(false)
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <AlertDialog open={open} onOpenChange={handleOpenChange}>
      <AlertDialogContent>
        <form onSubmit={submit} className="flex flex-col gap-4">
          <AlertDialogHeader>
            <AlertDialogMedia>
              <ShieldAlert />
            </AlertDialogMedia>
            <AlertDialogTitle>
              {t("auth.twoFactor.disableTitle")}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {t("auth.twoFactor.disableDesc")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <Field>
            <FieldLabel htmlFor="disable-two-factor-code">
              {t("auth.twoFactor.authCode")}
            </FieldLabel>
            <Input
              id="disable-two-factor-code"
              inputMode="numeric"
              autoComplete="one-time-code"
              value={code}
              disabled={disable.isPending}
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
            <Button
              type="submit"
              variant="destructive"
              disabled={disable.isPending}
            >
              {t("auth.twoFactor.disableSubmit")}
            </Button>
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  )
}
