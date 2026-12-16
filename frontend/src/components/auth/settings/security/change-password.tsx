import { cn } from "cn"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { errorMessage, useChangePassword } from "@/features/sessions/hooks"

export type ChangePasswordProps = {
  className?: string
}

/// Change the current account's password.
export function ChangePassword({ className }: ChangePasswordProps) {
  const change = useChangePassword()
  const [currentPassword, setCurrentPassword] = useState("")
  const [newPassword, setNewPassword] = useState("")
  const [confirmPassword, setConfirmPassword] = useState("")
  const [status, setStatus] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    setStatus(null)
    setError(null)

    if (newPassword !== confirmPassword) {
      setError("The passwords do not match.")
      return
    }

    try {
      await change.mutateAsync({ currentPassword, newPassword })
      setCurrentPassword("")
      setNewPassword("")
      setConfirmPassword("")
      setStatus("Password changed.")
    } catch (cause) {
      setError(errorMessage(cause))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">Change password</h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
          <CardContent className="flex flex-col gap-4">
            <Field>
              <FieldLabel htmlFor="current-password">
                Current password
              </FieldLabel>
              <Input
                id="current-password"
                type="password"
                autoComplete="current-password"
                value={currentPassword}
                disabled={change.isPending}
                onChange={(event) => setCurrentPassword(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="new-password">New password</FieldLabel>
              <Input
                id="new-password"
                type="password"
                autoComplete="new-password"
                value={newPassword}
                disabled={change.isPending}
                onChange={(event) => setNewPassword(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="confirm-password">
                Confirm password
              </FieldLabel>
              <Input
                id="confirm-password"
                type="password"
                autoComplete="new-password"
                value={confirmPassword}
                disabled={change.isPending}
                onChange={(event) => setConfirmPassword(event.target.value)}
                required
              />
            </Field>
            {error ? (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            ) : null}
            {status ? (
              <p role="status" className="text-sm text-emerald-600">
                {status}
              </p>
            ) : null}
          </CardContent>
          <CardFooter>
            <Button type="submit" size="sm" disabled={change.isPending}>
              Change password
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
