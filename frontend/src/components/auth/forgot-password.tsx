import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  errorMessage,
  useRequestPasswordReset,
} from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { RESET_LINK_SENT_STORAGE_KEY } from "./reset-link-sent"

export type ForgotPasswordProps = {
  className?: string
}

/// Render the password-reset request form.
export function ForgotPassword({ className }: ForgotPasswordProps) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const requestReset = useRequestPasswordReset()
  const [email, setEmail] = useState("")

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const address = email.trim()

    requestReset.mutate(address, {
      onSuccess: () => {
        try {
          sessionStorage.setItem(RESET_LINK_SENT_STORAGE_KEY, address)
        } catch {
          // The confirmation still renders without the address hint.
        }
        void navigate({ to: "/auth/reset-link-sent" })
      },
    })
  }

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">{t("auth.forgot.title")}</h1>
      </CardHeader>

      <CardContent>
        <form onSubmit={submit} noValidate>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="email">{t("common.email")}</FieldLabel>
              <Input
                id="email"
                name="email"
                type="email"
                autoComplete="email"
                placeholder="m@example.com"
                required
                disabled={requestReset.isPending}
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </Field>

            {requestReset.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(requestReset.error)}
              </p>
            ) : null}

            <Button type="submit" disabled={requestReset.isPending}>
              {t("auth.forgot.submit")}
            </Button>
          </FieldGroup>
        </form>

        <div className="mt-4 flex flex-col items-center gap-3">
          <FieldDescription className="text-center">
            {t("auth.forgot.remember")}{" "}
            <Link to="/auth/sign-in" className="underline underline-offset-4">
              {t("auth.signIn.submit")}
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
