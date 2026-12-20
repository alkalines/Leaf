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
  useBeginTwoFactor,
  useConfirmTwoFactor,
} from "@/features/sessions/hooks"
import { errorMessage } from "@/lib/api"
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
      toast.success("Two-factor authentication enabled.")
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
          <DialogTitle>Enable two-factor authentication</DialogTitle>
          <DialogDescription>
            {step === "start"
              ? "Start enrollment to receive an authenticator secret."
              : step === "verify"
                ? "Add the secret to your authenticator app, then confirm a code."
                : "Store these recovery codes somewhere safe. They are shown once."}
          </DialogDescription>
        </DialogHeader>

        {step === "start" && (
          <div className="flex justify-end gap-2 animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200">
            <DialogClose asChild>
              <Button type="button" variant="outline">
                Cancel
              </Button>
            </DialogClose>
            <Button
              type="button"
              disabled={begin.isPending}
              onClick={() => void start()}
            >
              Start activation
            </Button>
          </div>
        )}

        {step === "verify" && activation && (
          <form
            onSubmit={verify}
            className="flex flex-col gap-4 animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
          >
            <Field>
              <FieldLabel htmlFor="two-factor-secret">Setup key</FieldLabel>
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
                  aria-label="Copy setup key"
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
                Code from the app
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
                  Cancel
                </Button>
              </DialogClose>
              <Button type="submit" disabled={confirm.isPending}>
                Confirm activation
              </Button>
            </DialogFooter>
          </form>
        )}

        {step === "backupCodes" && (
          <div className="flex flex-col gap-4 animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200">
            <BackupCodes codes={codes} />
            <DialogFooter>
              <Button type="button" onClick={() => handleOpenChange(false)}>
                Done
              </Button>
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
