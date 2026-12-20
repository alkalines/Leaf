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
import { useDisableTwoFactor } from "@/features/sessions/hooks"
import { errorMessage } from "@/lib/api"

export type DisableTwoFactorDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
}

/// Confirm turning two-factor off with a valid code.
export function DisableTwoFactorDialog({
  open,
  onOpenChange,
}: DisableTwoFactorDialogProps) {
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
      toast.success("Two-factor authentication disabled.")
      handleOpenChange(false)
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    // shared-components: allowed — the two-factor confirmation needs a code field and icon
    <AlertDialog open={open} onOpenChange={handleOpenChange}>
      <AlertDialogContent>
        <form onSubmit={submit} className="flex flex-col gap-4">
          <AlertDialogHeader>
            <AlertDialogMedia>
              <ShieldAlert />
            </AlertDialogMedia>
            <AlertDialogTitle>
              Disable two-factor authentication
            </AlertDialogTitle>
            <AlertDialogDescription>
              Enter a code from your authenticator app to turn two-factor off.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <Field>
            <FieldLabel htmlFor="disable-two-factor-code">
              Authentication code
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
                Cancel
              </Button>
            </AlertDialogCancel>
            <Button
              type="submit"
              variant="destructive"
              disabled={disable.isPending}
            >
              Disable
            </Button>
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  )
}
