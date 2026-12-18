import { Check, Copy } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  errorMessage,
  useBeginTwoFactor,
  useConfirmTwoFactor,
} from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { RenderHook } from "@/lib/render-hooks"
import { BackupCodes } from "./backup-codes"

type Step = "start" | "verify" | "backupCodes"

export type EnableTwoFactorDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
}

/// Two-factor enrollment: start activation, confirm a code, show backup codes.
export function EnableTwoFactorDialog({
  open,
  onOpenChange,
}: EnableTwoFactorDialogProps) {
  const { t } = useTranslation()
  const begin = useBeginTwoFactor()
  const confirm = useConfirmTwoFactor()
  const [step, setStep] = useState<Step>("start")
  const [activation, setActivation] = useState<{
    secret: string
    otpauth_uri: string
  } | null>(null)
  const [code, setCode] = useState("")
  const [codes, setCodes] = useState<string[]>([])
  const [copied, setCopied] = useState(false)

  function reset() {
    setStep("start")
    setActivation(null)
    setCode("")
    setCodes([])
    setCopied(false)
  }

  function handleOpenChange(next: boolean) {
    if (!next) reset()
    onOpenChange(next)
  }

  async function start() {
    try {
      const data = await begin.mutateAsync()
      setActivation(data)
      setStep("verify")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function verify(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      const data = await confirm.mutateAsync(code.trim())
      setCodes(data.recovery_codes)
      setStep("backupCodes")
      toast.success(t("auth.twoFactor.enabledToast"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function copySecret() {
    if (!activation) return
    await navigator.clipboard.writeText(activation.secret)
    setCopied(true)
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{t("auth.twoFactor.enableTitle")}</DialogTitle>
          <DialogDescription>
            {step === "start"
              ? t("auth.twoFactor.startDesc")
              : step === "verify"
                ? t("auth.twoFactor.verifyDesc")
                : t("auth.twoFactor.codesDesc")}
          </DialogDescription>
        </DialogHeader>
        <RenderHook position="form-steps" formStep={step} />

        {step === "start" && (
          <div className="flex justify-end gap-2">
            <DialogClose asChild>
              <Button type="button" variant="outline">
                {t("common.cancel")}
              </Button>
            </DialogClose>
            <Button
              type="button"
              disabled={begin.isPending}
              onClick={() => void start()}
            >
              {t("auth.twoFactor.start")}
            </Button>
          </div>
        )}

        {step === "verify" && activation && (
          <form onSubmit={verify} className="flex flex-col gap-4">
            <Field>
              <FieldLabel htmlFor="two-factor-secret">
                {t("auth.twoFactor.setupKey")}
              </FieldLabel>
              <div className="flex gap-2">
                <Input
                  id="two-factor-secret"
                  value={activation.secret}
                  readOnly
                />
                <Button
                  type="button"
                  variant="outline"
                  size="icon"
                  aria-label={t("auth.twoFactor.copySetupKey")}
                  onClick={() => void copySecret()}
                >
                  {copied ? (
                    <Check className="size-4" />
                  ) : (
                    <Copy className="size-4" />
                  )}
                </Button>
              </div>
            </Field>
            <Field>
              <FieldLabel htmlFor="two-factor-code">
                {t("auth.twoFactor.codeFromApp")}
              </FieldLabel>
              <Input
                id="two-factor-code"
                inputMode="numeric"
                autoComplete="one-time-code"
                value={code}
                disabled={confirm.isPending}
                onChange={(event) => setCode(event.target.value)}
                required
              />
            </Field>
            <DialogFooter>
              <DialogClose asChild>
                <Button type="button" variant="outline">
                  {t("common.cancel")}
                </Button>
              </DialogClose>
              <Button type="submit" disabled={confirm.isPending}>
                {t("auth.twoFactor.confirmActivation")}
              </Button>
            </DialogFooter>
          </form>
        )}

        {step === "backupCodes" && (
          <div className="flex flex-col gap-4">
            <BackupCodes codes={codes} />
            <DialogFooter>
              <Button type="button" onClick={() => handleOpenChange(false)}>
                {t("common.done")}
              </Button>
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
