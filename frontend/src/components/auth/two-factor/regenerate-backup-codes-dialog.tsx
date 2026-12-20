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
import { useRegenerateRecoveryCodes } from "@/features/sessions/hooks"
import { errorMessage } from "@/lib/api"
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
      toast.success("Recovery codes regenerated.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    // shared-components: allowed — the recovery-code dialog needs a code field and one-time codes
    <AlertDialog open={open} onOpenChange={handleOpenChange}>
      <AlertDialogContent>
        {codes.length > 0 ? (
          <div className="flex flex-col gap-4">
            <AlertDialogHeader>
              <AlertDialogMedia>
                <KeyRound />
              </AlertDialogMedia>
              <AlertDialogTitle>New recovery codes</AlertDialogTitle>
              <AlertDialogDescription>
                Store these codes now. They will not be shown again.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <BackupCodes codes={codes} />
            <AlertDialogFooter>
              <Button type="button" onClick={() => handleOpenChange(false)}>
                Done
              </Button>
            </AlertDialogFooter>
          </div>
        ) : (
          <form onSubmit={submit} className="flex flex-col gap-4">
            <AlertDialogHeader>
              <AlertDialogMedia>
                <KeyRound />
              </AlertDialogMedia>
              <AlertDialogTitle>Regenerate recovery codes</AlertDialogTitle>
              <AlertDialogDescription>
                Confirm with a code from your authenticator app.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <Field>
              <FieldLabel htmlFor="regenerate-two-factor-code">
                Authentication code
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
                  Cancel
                </Button>
              </AlertDialogCancel>
              <Button type="submit" disabled={regenerate.isPending}>
                Regenerate
              </Button>
            </AlertDialogFooter>
          </form>
        )}
      </AlertDialogContent>
    </AlertDialog>
  )
}
