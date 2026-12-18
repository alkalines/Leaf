import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { Eye, EyeOff } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import { errorMessage, useResetPassword } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { PasswordStrengthMeter } from "./password-strength-meter"

export type ResetPasswordProps = {
  className?: string
  token?: string
  redirectTo?: string
}

/// Render the new-password form for a reset token from the emailed link.
export function ResetPassword({
  className,
  token,
  redirectTo,
}: ResetPasswordProps) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const resetPassword = useResetPassword()
  const [password, setPassword] = useState("")
  const [confirmPassword, setConfirmPassword] = useState("")
  const [isPasswordVisible, setIsPasswordVisible] = useState(false)
  const [isConfirmPasswordVisible, setIsConfirmPasswordVisible] =
    useState(false)

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()

    if (!token) {
      toast.error(t("auth.reset.invalidToken"))
      return
    }

    if (password !== confirmPassword) {
      toast.error(t("auth.reset.mismatch"))
      return
    }

    resetPassword.mutate(
      { token, newPassword: password },
      {
        onSuccess: () => {
          toast.success(t("auth.reset.success"))
          void navigate({
            to: "/auth/sign-in",
            search: redirectTo ? { redirectTo } : {},
          })
        },
      },
    )
  }

  if (!token) {
    return (
      <Card className={cn("w-full max-w-sm", className)}>
        <CardHeader>
          <h1 className="text-xl font-semibold">{t("auth.reset.title")}</h1>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <p role="alert" className="text-sm text-destructive">
            {t("auth.reset.invalidToken")}
          </p>
          <Button asChild variant="outline">
            <Link to="/auth/sign-in">{t("auth.backToSignIn")}</Link>
          </Button>
        </CardContent>
      </Card>
    )
  }

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">{t("auth.reset.title")}</h1>
      </CardHeader>

      <CardContent>
        <form onSubmit={submit} noValidate>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="password">
                {t("auth.reset.newPassword")}
              </FieldLabel>
              <InputGroup>
                <InputGroupInput
                  id="password"
                  name="password"
                  type={isPasswordVisible ? "text" : "password"}
                  autoComplete="new-password"
                  required
                  disabled={resetPassword.isPending}
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                />
                <InputGroupAddon align="inline-end">
                  <InputGroupButton
                    size="icon-xs"
                    aria-label={
                      isPasswordVisible
                        ? t("auth.signIn.hidePassword")
                        : t("auth.signIn.showPassword")
                    }
                    onClick={() => setIsPasswordVisible((visible) => !visible)}
                  >
                    {isPasswordVisible ? <EyeOff /> : <Eye />}
                  </InputGroupButton>
                </InputGroupAddon>
              </InputGroup>
              <PasswordStrengthMeter password={password} />
            </Field>

            <Field>
              <FieldLabel htmlFor="confirmPassword">
                {t("auth.reset.confirmPassword")}
              </FieldLabel>
              <InputGroup>
                <InputGroupInput
                  id="confirmPassword"
                  name="confirmPassword"
                  type={isConfirmPasswordVisible ? "text" : "password"}
                  autoComplete="new-password"
                  required
                  disabled={resetPassword.isPending}
                  value={confirmPassword}
                  onChange={(event) => setConfirmPassword(event.target.value)}
                />
                <InputGroupAddon align="inline-end">
                  <InputGroupButton
                    size="icon-xs"
                    aria-label={
                      isConfirmPasswordVisible
                        ? t("auth.signIn.hidePassword")
                        : t("auth.signIn.showPassword")
                    }
                    onClick={() =>
                      setIsConfirmPasswordVisible((visible) => !visible)
                    }
                  >
                    {isConfirmPasswordVisible ? <EyeOff /> : <Eye />}
                  </InputGroupButton>
                </InputGroupAddon>
              </InputGroup>
            </Field>

            {resetPassword.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(resetPassword.error)}
              </p>
            ) : null}

            <Button type="submit" disabled={resetPassword.isPending}>
              {t("auth.reset.submit")}
            </Button>
          </FieldGroup>
        </form>

        <div className="mt-4 flex flex-col items-center gap-3">
          <FieldDescription className="text-center">
            <Link to="/auth/sign-in" className="underline underline-offset-4">
              {t("auth.backToSignIn")}
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
