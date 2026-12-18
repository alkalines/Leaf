import { cn } from "cn"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { errorMessage, useChangePassword } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export type ChangePasswordProps = {
  className?: string
}

/// Change the current account's password.
export function ChangePassword({ className }: ChangePasswordProps) {
  const { t } = useTranslation()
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
      setError(t("auth.security.passwordMismatch"))
      return
    }

    try {
      await change.mutateAsync({ currentPassword, newPassword })
      setCurrentPassword("")
      setNewPassword("")
      setConfirmPassword("")
      setStatus(t("auth.security.passwordChanged"))
    } catch (cause) {
      setError(errorMessage(cause))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">
        {t("auth.security.changePassword")}
      </h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
          <CardContent className="flex flex-col gap-4">
            <Field>
              <FieldLabel htmlFor="current-password">
                {t("settings.changeEmail.currentPassword")}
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
              <FieldLabel htmlFor="new-password">
                {t("auth.security.newPassword")}
              </FieldLabel>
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
                {t("auth.security.confirmPassword")}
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
              {t("auth.security.changePassword")}
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
