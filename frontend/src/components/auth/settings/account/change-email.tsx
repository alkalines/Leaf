import { cn } from "cn"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  errorMessage,
  useChangeEmail,
  useSession,
} from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export type ChangeEmailProps = {
  className?: string
}

/// Change the account email; the panel requires the current password.
export function ChangeEmail({ className }: ChangeEmailProps) {
  const session = useSession()
  const change = useChangeEmail()
  const { t } = useTranslation()
  const [email, setEmail] = useState("")
  const [currentPassword, setCurrentPassword] = useState("")

  useEffect(() => {
    if (session.data) setEmail(session.data.email)
  }, [session.data])

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await change.mutateAsync({ newEmail: email.trim(), currentPassword })
      setCurrentPassword("")
      toast.success(t("settings.changeEmail.updated"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">
        {t("settings.changeEmail.title")}
      </h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
          <CardContent className="flex flex-col gap-4">
            <Field>
              <FieldLabel htmlFor="change-email-address">
                {t("settings.profile.email")}
              </FieldLabel>
              <Input
                id="change-email-address"
                type="email"
                autoComplete="email"
                value={email}
                disabled={!session.data || change.isPending}
                onChange={(event) => setEmail(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="change-email-password">
                {t("settings.changeEmail.currentPassword")}
              </FieldLabel>
              <Input
                id="change-email-password"
                type="password"
                autoComplete="current-password"
                value={currentPassword}
                disabled={!session.data || change.isPending}
                onChange={(event) => setCurrentPassword(event.target.value)}
                required
              />
            </Field>
          </CardContent>
          <CardFooter>
            <Button
              type="submit"
              size="sm"
              disabled={!session.data || change.isPending}
            >
              {t("settings.changeEmail.submit")}
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
